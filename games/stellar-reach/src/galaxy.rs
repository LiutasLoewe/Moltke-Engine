use std::collections::{BTreeMap, BTreeSet};

use crate::galaxy_density::{
    GalaxyDensityProfile, REFERENCE_GALAXY_RADIUS, radius_for_system_count,
};
use crate::galaxy_geometry::GalaxyBounds;

use moltke_core::{
    DeterministicRng, EdgeId, GraphError, MapEdge, MapGraph, MapNode, NodeId, Position3,
};

pub const DEFAULT_SYSTEM_COUNT: usize = 80;
pub const MIN_SYSTEM_COUNT: usize = 8;
pub const MAX_SYSTEM_COUNT: usize = 1_500;
pub const MIN_SYSTEM_SPACING: i64 = 40;
pub const GALACTIC_CORE_EXCLUSION_RADIUS: i64 = 110;

const MAX_PLACEMENT_ATTEMPTS: usize = 10_000;
const PLANET_ROMAN_NUMERALS: [&str; 8] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"];
const MOON_SUFFIXES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GalaxyShape {
    Elliptical,
    Ring,
    Spiral2,
    Spiral3,
    #[default]
    Spiral4,
    Spiral6,
    BarredSpiral,
    Starburst,
    Cartwheel,
    Spoked,
}

impl GalaxyShape {
    pub const ALL: [Self; 10] = [
        Self::Elliptical,
        Self::Ring,
        Self::Spiral2,
        Self::Spiral3,
        Self::Spiral4,
        Self::Spiral6,
        Self::BarredSpiral,
        Self::Starburst,
        Self::Cartwheel,
        Self::Spoked,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Elliptical => "Elliptical",
            Self::Ring => "Ring",
            Self::Spiral2 => "Spiral · 2 arms",
            Self::Spiral3 => "Spiral · 3 arms",
            Self::Spiral4 => "Spiral · 4 arms",
            Self::Spiral6 => "Spiral · 6 arms",
            Self::BarredSpiral => "Barred spiral",
            Self::Starburst => "Starburst",
            Self::Cartwheel => "Cartwheel",
            Self::Spoked => "Spoked",
        }
    }

    /// Minimum named galaxy size for this layout, following Stellaris-style shape availability.
    pub const fn minimum_system_count(self) -> usize {
        match self {
            Self::Spiral6 => 800,
            Self::Spiral3 => 400,
            Self::Spiral4 | Self::Starburst | Self::Cartwheel | Self::Spoked => 600,
            Self::Elliptical | Self::Ring | Self::Spiral2 | Self::BarredSpiral => 200,
        }
    }
}

/// Named galaxy sizes inspired by the established grand-strategy size ladder.
/// Custom keeps Stellar Reach's wider 8–1,500 system range available.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GalaxySize {
    Tiny,
    Small,
    #[default]
    Medium,
    Large,
    VeryLarge,
    Custom,
}

impl GalaxySize {
    pub const ALL: [Self; 6] = [
        Self::Tiny,
        Self::Small,
        Self::Medium,
        Self::Large,
        Self::VeryLarge,
        Self::Custom,
    ];

    pub const PRESETS: [Self; 5] = [
        Self::Tiny,
        Self::Small,
        Self::Medium,
        Self::Large,
        Self::VeryLarge,
    ];

    pub const fn system_count(self) -> Option<usize> {
        match self {
            Self::Tiny => Some(200),
            Self::Small => Some(400),
            Self::Medium => Some(600),
            Self::Large => Some(800),
            Self::VeryLarge => Some(1_000),
            Self::Custom => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Tiny => "Tiny",
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
            Self::VeryLarge => "Very Large",
            Self::Custom => "Custom",
        }
    }

    pub fn from_system_count(count: usize) -> Self {
        match count {
            200 => Self::Tiny,
            400 => Self::Small,
            600 => Self::Medium,
            800 => Self::Large,
            1_000 => Self::VeryLarge,
            _ => Self::Custom,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StarClass {
    OType,
    BType,
    AType,
    FType,
    GType,
    KType,
    MType,
    RedGiant,
    WhiteDwarf,
    NeutronStar,
    Pulsar,
    BlackHole,
}

impl StarClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::OType => "Class O · blue star",
            Self::BType => "Class B · blue-white star",
            Self::AType => "Class A · white star",
            Self::FType => "Class F · yellow-white star",
            Self::GType => "Class G · yellow star",
            Self::KType => "Class K · orange star",
            Self::MType => "Class M · red dwarf",
            Self::RedGiant => "Red giant",
            Self::WhiteDwarf => "White dwarf",
            Self::NeutronStar => "Neutron star",
            Self::Pulsar => "Pulsar",
            Self::BlackHole => "Black hole",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::OType => "star_class_o",
            Self::BType => "star_class_b",
            Self::AType => "star_class_a",
            Self::FType => "star_class_f",
            Self::GType => "star_class_g",
            Self::KType => "star_class_k",
            Self::MType => "star_class_m",
            Self::RedGiant => "star_red_giant",
            Self::WhiteDwarf => "star_white_dwarf",
            Self::NeutronStar => "star_neutron",
            Self::Pulsar => "star_pulsar",
            Self::BlackHole => "star_black_hole",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::OType => [150, 190, 255],
            Self::BType => [163, 199, 255],
            Self::AType => [220, 229, 255],
            Self::FType => [255, 239, 190],
            Self::GType => [255, 220, 126],
            Self::KType => [255, 174, 101],
            Self::MType => [239, 100, 91],
            Self::RedGiant => [255, 112, 82],
            Self::WhiteDwarf => [198, 218, 255],
            Self::NeutronStar => [177, 174, 255],
            Self::Pulsar => [120, 221, 255],
            Self::BlackHole => [113, 92, 153],
        }
    }

    fn habitable_zone_chance(self) -> u64 {
        match self {
            Self::FType | Self::GType | Self::KType => 72,
            Self::AType => 48,
            Self::MType => 34,
            Self::BType => 20,
            Self::OType => 8,
            Self::WhiteDwarf => 6,
            Self::RedGiant => 3,
            Self::NeutronStar | Self::Pulsar | Self::BlackHole => 0,
        }
    }

    /// Approximate circumstellar habitable-zone bounds in the generator's orbit units.
    fn habitable_zone_bounds(self) -> Option<(u16, u16)> {
        match self {
            Self::MType => Some((100, 190)),
            Self::KType => Some((125, 245)),
            Self::GType => Some((165, 315)),
            Self::FType => Some((225, 390)),
            Self::AType => Some((290, 500)),
            Self::BType => Some((390, 650)),
            Self::OType => Some((520, 850)),
            Self::RedGiant => Some((350, 760)),
            Self::WhiteDwarf => Some((55, 105)),
            Self::NeutronStar | Self::Pulsar | Self::BlackHole => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanetType {
    Continental,
    Ocean,
    Tropical,
    Arid,
    Desert,
    Savannah,
    Arctic,
    Alpine,
    Tundra,
    Barren,
    Toxic,
    Molten,
    GasGiant,
    IceGiant,
}

impl PlanetType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Continental => "Continental world",
            Self::Ocean => "Ocean world",
            Self::Tropical => "Tropical world",
            Self::Arid => "Arid world",
            Self::Desert => "Desert world",
            Self::Savannah => "Savannah world",
            Self::Arctic => "Arctic world",
            Self::Alpine => "Alpine world",
            Self::Tundra => "Tundra world",
            Self::Barren => "Barren world",
            Self::Toxic => "Toxic world",
            Self::Molten => "Molten world",
            Self::GasGiant => "Gas giant",
            Self::IceGiant => "Ice giant",
        }
    }

    pub fn is_habitable_candidate(self) -> bool {
        matches!(
            self,
            Self::Continental
                | Self::Ocean
                | Self::Tropical
                | Self::Arid
                | Self::Desert
                | Self::Savannah
                | Self::Arctic
                | Self::Alpine
                | Self::Tundra
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanetModifier {
    RichMineralSeams,
    RareCrystalDeposits,
    AncientRuins,
    SubsurfaceOcean,
    DenseAtmosphere,
    VolcanicInstability,
    ToxicWeather,
    LowGravity,
    StrongMagnetosphere,
    GeothermalPlumes,
}

impl PlanetModifier {
    pub fn label(self) -> &'static str {
        match self {
            Self::RichMineralSeams => "Rich mineral seams",
            Self::RareCrystalDeposits => "Rare crystal deposits",
            Self::AncientRuins => "Ancient ruins",
            Self::SubsurfaceOcean => "Subsurface ocean",
            Self::DenseAtmosphere => "Dense atmosphere",
            Self::VolcanicInstability => "Volcanic instability",
            Self::ToxicWeather => "Toxic weather",
            Self::LowGravity => "Low gravity",
            Self::StrongMagnetosphere => "Strong magnetosphere",
            Self::GeothermalPlumes => "Geothermal plumes",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::RichMineralSeams => "Unusually accessible mineral deposits.",
            Self::RareCrystalDeposits => {
                "Crystalline formations may support specialist extraction."
            }
            Self::AncientRuins => "Structures indicate a much older presence.",
            Self::SubsurfaceOcean => "Liquid water is trapped below the crust.",
            Self::DenseAtmosphere => "High atmospheric pressure complicates surface operations.",
            Self::VolcanicInstability => "Frequent eruptions make construction difficult.",
            Self::ToxicWeather => "Reactive atmospheric compounds create dangerous weather.",
            Self::LowGravity => "Low surface gravity changes construction and logistics.",
            Self::StrongMagnetosphere => {
                "A strong magnetic field shields the surface from radiation."
            }
            Self::GeothermalPlumes => {
                "Accessible geothermal activity offers an energy opportunity."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanetaryFeature {
    FertileLowlands,
    MountainRanges,
    DeepOceans,
    VastDeserts,
    GlacialShelves,
    AncientCraters,
    CrystalFormations,
    VastCaverns,
    MethaneSeas,
    VolcanicFields,
    FloatingIslands,
    MetalRichMantle,
    GasGiantBands,
    StormSystems,
    AmmoniaClouds,
}

impl PlanetaryFeature {
    pub fn label(self) -> &'static str {
        match self {
            Self::FertileLowlands => "Fertile lowlands",
            Self::MountainRanges => "Mountain ranges",
            Self::DeepOceans => "Deep oceans",
            Self::VastDeserts => "Vast deserts",
            Self::GlacialShelves => "Glacial shelves",
            Self::AncientCraters => "Ancient craters",
            Self::CrystalFormations => "Crystal formations",
            Self::VastCaverns => "Vast caverns",
            Self::MethaneSeas => "Methane seas",
            Self::VolcanicFields => "Volcanic fields",
            Self::FloatingIslands => "Floating islands",
            Self::MetalRichMantle => "Metal-rich mantle",
            Self::GasGiantBands => "Gas giant bands",
            Self::StormSystems => "Storm systems",
            Self::AmmoniaClouds => "Ammonia clouds",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Moon {
    pub id: u32,
    pub name: String,
    pub orbital_distance: u16,
    pub orbital_angle_degrees: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Planet {
    pub id: u32,
    pub name: String,
    pub planet_type: PlanetType,
    pub size: u8,
    pub habitable: bool,
    pub orbital_distance: u16,
    pub orbital_angle_degrees: u16,
    pub moons: Vec<Moon>,
    pub modifiers: Vec<PlanetModifier>,
    pub features: Vec<PlanetaryFeature>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StarSystem {
    pub id: NodeId,
    pub name: String,
    pub star_class: StarClass,
    pub stellar_components: u8,
    pub asteroid_belts: u8,
    /// Semimajor-axis-like orbit positions for each generated asteroid belt.
    pub asteroid_belt_orbits: Vec<u16>,
    pub planets: Vec<Planet>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Galaxy {
    seed: u64,
    shape: GalaxyShape,
    radius: i64,
    bounds: GalaxyBounds,
    core_exclusion_radius: i64,
    systems: Vec<StarSystem>,
    graph: MapGraph,
}

impl Galaxy {
    pub fn generate(seed: u64, system_count: usize) -> Result<Self, GalaxyError> {
        Self::generate_with_shape(seed, system_count, GalaxyShape::default())
    }

    pub fn generate_with_shape(
        seed: u64,
        system_count: usize,
        shape: GalaxyShape,
    ) -> Result<Self, GalaxyError> {
        if !(MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT).contains(&system_count) {
            return Err(GalaxyError::InvalidSystemCount(system_count));
        }
        // Custom maps below the named Stellaris-style size ladder remain flexible.
        // At named sizes and above, enforce the selected shape's documented minimum.
        if system_count >= 200 && system_count < shape.minimum_system_count() {
            return Err(GalaxyError::ShapeRequiresLargerGalaxy {
                shape,
                minimum: shape.minimum_system_count(),
                actual: system_count,
            });
        }

        let mut rng = DeterministicRng::seeded(seed);
        let radius = radius_for_system_count(system_count);
        let core_scale = radius / REFERENCE_GALAXY_RADIUS;
        let core_exclusion_radius =
            (GALACTIC_CORE_EXCLUSION_RADIUS as f64 * core_scale).round() as i64;
        let density_profile = GalaxyDensityProfile::new(&mut rng, shape, radius);
        let bounds = density_profile.bounds();
        let positions = generate_positions(
            &mut rng,
            &density_profile,
            system_count,
            core_exclusion_radius,
        )?;
        let mut graph = MapGraph::default();
        let mut systems = Vec::with_capacity(system_count);
        let mut next_planet_id = 1_u32;
        let mut next_moon_id = 1_u32;

        for (index, position) in positions.iter().copied().enumerate() {
            let system_number =
                u32::try_from(index + 1).map_err(|_| GalaxyError::IdentifierOverflow)?;
            let star_class = generate_star_class(&mut rng);
            let name = format!("SR-{system_number:04}");

            graph
                .add_node(MapNode {
                    id: NodeId(system_number),
                    key: format!("system_{system_number:04}"),
                    position: Some(position),
                    tags: BTreeSet::from(["star_system".to_owned(), star_class.tag().to_owned()]),
                })
                .map_err(GalaxyError::Graph)?;

            let stellar_components = match random_range(&mut rng, 100) {
                0..=1 => 3,
                2..=11 => 2,
                _ => 1,
            };
            let requested_asteroid_belts = if random_range(&mut rng, 100) < 28 {
                (random_range(&mut rng, 2) + 1) as usize
            } else {
                0
            };

            let stellar_stability_factor = match stellar_components {
                1 => 100,
                2 => 70,
                _ => 45,
            };
            let planet_count = (random_range(&mut rng, 7) + 2) as usize;
            let mut planets = Vec::with_capacity(planet_count);
            let mut previous_orbit_distance = 45_i64;
            for (planet_index, roman) in PLANET_ROMAN_NUMERALS.iter().take(planet_count).enumerate()
            {
                let planet_type = generate_planet_type(&mut rng, planet_index);
                let orbital_spacing =
                    35_i64 + planet_index as i64 * 12 + random_signed(&mut rng, 6);
                let orbital_distance = previous_orbit_distance + orbital_spacing;
                previous_orbit_distance = orbital_distance;
                let in_habitable_orbit =
                    star_class
                        .habitable_zone_bounds()
                        .is_some_and(|(minimum, maximum)| {
                            (minimum..=maximum).contains(&(orbital_distance as u16))
                        });
                let habitable_chance =
                    star_class.habitable_zone_chance() * stellar_stability_factor / 100;
                let habitable = planet_type.is_habitable_candidate()
                    && in_habitable_orbit
                    && random_range(&mut rng, 100) < habitable_chance;

                let orbital_angle_degrees = random_range(&mut rng, 36_000) as u16 / 100;
                let planet_name = format!("{name}-{roman}");
                let moon_count = generate_moon_count(&mut rng, planet_type);
                let mut moons = Vec::with_capacity(moon_count);

                for moon_index in 0..moon_count {
                    let moon_id = next_moon_id;
                    next_moon_id = next_moon_id
                        .checked_add(1)
                        .ok_or(GalaxyError::IdentifierOverflow)?;
                    let moon_name = format!(
                        "{}-{}",
                        planet_name,
                        MOON_SUFFIXES[moon_index.min(MOON_SUFFIXES.len() - 1)]
                    );
                    let moon_distance = 12_i64 + moon_index as i64 * 9 + random_signed(&mut rng, 2);
                    moons.push(Moon {
                        id: moon_id,
                        name: moon_name,
                        orbital_distance: moon_distance as u16,
                        orbital_angle_degrees: random_range(&mut rng, 36_000) as u16 / 100,
                    });
                }

                let mut modifiers = Vec::new();
                if random_range(&mut rng, 100) < 28 {
                    modifiers.push(generate_planet_modifier(&mut rng));
                }
                if random_range(&mut rng, 100) < 4 {
                    let second = generate_planet_modifier(&mut rng);
                    if !modifiers.contains(&second) {
                        modifiers.push(second);
                    }
                }

                let features = generate_planet_features(&mut rng, planet_type);
                planets.push(Planet {
                    id: next_planet_id,
                    name: planet_name,
                    planet_type,
                    size: (4 + random_range(&mut rng, 17)) as u8,
                    habitable,
                    orbital_distance: orbital_distance as u16,
                    orbital_angle_degrees,
                    moons,
                    modifiers,
                    features,
                });

                next_planet_id = next_planet_id
                    .checked_add(1)
                    .ok_or(GalaxyError::IdentifierOverflow)?;
            }

            let asteroid_belt_orbits =
                generate_asteroid_belt_orbits(&mut rng, &planets, requested_asteroid_belts);
            let asteroid_belts = asteroid_belt_orbits.len() as u8;

            systems.push(StarSystem {
                id: NodeId(system_number),
                name,
                star_class,
                stellar_components,
                asteroid_belts,
                asteroid_belt_orbits,
                planets,
            });
        }

        // Two guaranteed habitable worlds provide reliable starting locations for the initial empires.
        for system in systems.iter_mut().take(2) {
            let homeworld = system
                .planets
                .first_mut()
                .expect("generated systems always have planets");
            homeworld.planet_type = PlanetType::Continental;
            homeworld.habitable = true;
        }

        add_hyperlanes(&mut graph, &positions, core_exclusion_radius)?;
        graph.validate().map_err(GalaxyError::Graph)?;

        Ok(Self {
            seed,
            shape,
            radius: radius.round() as i64,
            bounds,
            core_exclusion_radius,
            systems,
            graph,
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn shape(&self) -> GalaxyShape {
        self.shape
    }

    pub fn radius(&self) -> i64 {
        self.radius
    }

    pub fn bounds(&self) -> GalaxyBounds {
        self.bounds
    }

    pub fn core_exclusion_radius(&self) -> i64 {
        self.core_exclusion_radius
    }

    pub fn systems(&self) -> &[StarSystem] {
        &self.systems
    }

    pub fn graph(&self) -> &MapGraph {
        &self.graph
    }

    pub fn total_planets(&self) -> usize {
        self.systems.iter().map(|system| system.planets.len()).sum()
    }

    pub fn total_moons(&self) -> usize {
        self.systems
            .iter()
            .flat_map(|system| &system.planets)
            .map(|planet| planet.moons.len())
            .sum()
    }

    pub fn habitable_planets(&self) -> usize {
        self.systems
            .iter()
            .flat_map(|system| &system.planets)
            .filter(|planet| planet.habitable)
            .count()
    }
}

fn random_range(rng: &mut DeterministicRng, upper_exclusive: u64) -> u64 {
    rng.range(upper_exclusive)
        .expect("galaxy generation only uses non-empty random ranges")
}

fn random_signed(rng: &mut DeterministicRng, magnitude: i64) -> i64 {
    random_range(rng, (magnitude * 2 + 1) as u64) as i64 - magnitude
}

fn generate_positions(
    rng: &mut DeterministicRng,
    profile: &GalaxyDensityProfile,
    count: usize,
    core_exclusion_radius: i64,
) -> Result<Vec<Position3>, GalaxyError> {
    let mut positions = Vec::with_capacity(count);
    let mut buckets: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();

    for _ in 0..count {
        let mut accepted = None;
        for _ in 0..MAX_PLACEMENT_ATTEMPTS {
            let (x, y) = profile.sample_candidate(rng);
            let density_roll = random_range(rng, 1_000_001) as f64 / 1_000_000.0;
            if density_roll > profile.acceptance_probability(x, y) {
                continue;
            }

            let candidate = Position3 {
                x: x.round() as i64,
                y: y.round() as i64,
                z: random_signed(rng, 18),
            };
            if position_is_outside_core(candidate, core_exclusion_radius)
                && position_is_clear(candidate, &buckets, &positions)
            {
                accepted = Some(candidate);
                break;
            }
        }

        let position = accepted.ok_or(GalaxyError::SpatialPackingFailed {
            placed: positions.len(),
            requested: count,
        })?;
        let cell = cell_for(position);
        buckets.entry(cell).or_default().push(positions.len());
        positions.push(position);
    }

    Ok(positions)
}

fn position_is_outside_core(position: Position3, core_exclusion_radius: i64) -> bool {
    let radius_squared = i128::from(core_exclusion_radius).pow(2);
    let distance_squared = i128::from(position.x).pow(2) + i128::from(position.y).pow(2);
    distance_squared >= radius_squared
}

fn cell_for(position: Position3) -> (i64, i64) {
    (
        position.x.div_euclid(MIN_SYSTEM_SPACING),
        position.y.div_euclid(MIN_SYSTEM_SPACING),
    )
}

fn systems_too_close(dx: i128, dy: i128) -> bool {
    let minimum_distance_squared = i128::from(MIN_SYSTEM_SPACING).pow(2);
    dx.pow(2) + dy.pow(2) < minimum_distance_squared
}

fn position_is_clear(
    position: Position3,
    buckets: &BTreeMap<(i64, i64), Vec<usize>>,
    positions: &[Position3],
) -> bool {
    let (cell_x, cell_y) = cell_for(position);
    for offset_x in -1..=1 {
        for offset_y in -1..=1 {
            let Some(indices) = buckets.get(&(cell_x + offset_x, cell_y + offset_y)) else {
                continue;
            };
            for index in indices {
                let existing = positions[*index];
                let dx = i128::from(position.x) - i128::from(existing.x);
                let dy = i128::from(position.y) - i128::from(existing.y);
                if systems_too_close(dx, dy) {
                    return false;
                }
            }
        }
    }

    true
}

fn generate_star_class(rng: &mut DeterministicRng) -> StarClass {
    match random_range(rng, 1_000) {
        0..=649 => StarClass::MType,
        650..=799 => StarClass::KType,
        800..=879 => StarClass::GType,
        880..=939 => StarClass::FType,
        940..=969 => StarClass::AType,
        970..=984 => StarClass::BType,
        985..=989 => StarClass::OType,
        990..=993 => StarClass::RedGiant,
        994..=996 => StarClass::WhiteDwarf,
        997 => StarClass::NeutronStar,
        998 => StarClass::Pulsar,
        _ => StarClass::BlackHole,
    }
}

fn generate_planet_type(rng: &mut DeterministicRng, orbital_index: usize) -> PlanetType {
    if orbital_index == 0 {
        return match random_range(rng, 100) {
            0..=17 => PlanetType::Molten,
            18..=44 => PlanetType::Desert,
            45..=69 => PlanetType::Barren,
            70..=81 => PlanetType::Toxic,
            82..=94 => PlanetType::Arid,
            _ => PlanetType::Continental,
        };
    }

    if orbital_index <= 4 {
        return match random_range(rng, 100) {
            0..=15 => PlanetType::Continental,
            16..=27 => PlanetType::Ocean,
            28..=37 => PlanetType::Tropical,
            38..=49 => PlanetType::Arid,
            50..=60 => PlanetType::Desert,
            61..=68 => PlanetType::Savannah,
            69..=77 => PlanetType::Arctic,
            78..=86 => PlanetType::Alpine,
            87..=95 => PlanetType::Tundra,
            _ => PlanetType::Barren,
        };
    }

    match random_range(rng, 100) {
        0..=31 => PlanetType::GasGiant,
        32..=52 => PlanetType::IceGiant,
        53..=68 => PlanetType::Arctic,
        69..=78 => PlanetType::Tundra,
        79..=89 => PlanetType::Barren,
        _ => PlanetType::Desert,
    }
}

fn generate_asteroid_belt_orbits(
    rng: &mut DeterministicRng,
    planets: &[Planet],
    requested_belts: usize,
) -> Vec<u16> {
    let mut available_gaps = planets
        .windows(2)
        .map(|pair| {
            let inner = u32::from(pair[0].orbital_distance);
            let outer = u32::from(pair[1].orbital_distance);
            ((inner + outer) / 2) as u16
        })
        .collect::<Vec<_>>();

    let belt_count = requested_belts.min(available_gaps.len());
    let mut belts = Vec::with_capacity(belt_count);
    for _ in 0..belt_count {
        let gap_index = random_range(rng, available_gaps.len() as u64) as usize;
        belts.push(available_gaps.swap_remove(gap_index));
    }
    belts.sort_unstable();
    belts
}

fn generate_moon_count(rng: &mut DeterministicRng, planet_type: PlanetType) -> usize {
    match planet_type {
        PlanetType::GasGiant => random_range(rng, 5) as usize,
        PlanetType::IceGiant => random_range(rng, 4) as usize,
        _ if random_range(rng, 100) < 18 => 1,
        _ => 0,
    }
}

fn generate_planet_modifier(rng: &mut DeterministicRng) -> PlanetModifier {
    match random_range(rng, 10) {
        0 => PlanetModifier::RichMineralSeams,
        1 => PlanetModifier::RareCrystalDeposits,
        2 => PlanetModifier::AncientRuins,
        3 => PlanetModifier::SubsurfaceOcean,
        4 => PlanetModifier::DenseAtmosphere,
        5 => PlanetModifier::VolcanicInstability,
        6 => PlanetModifier::ToxicWeather,
        7 => PlanetModifier::LowGravity,
        8 => PlanetModifier::StrongMagnetosphere,
        _ => PlanetModifier::GeothermalPlumes,
    }
}

fn generate_planet_features(
    rng: &mut DeterministicRng,
    planet_type: PlanetType,
) -> Vec<PlanetaryFeature> {
    let pool: &[PlanetaryFeature] = match planet_type {
        PlanetType::Continental | PlanetType::Tropical => &[
            PlanetaryFeature::FertileLowlands,
            PlanetaryFeature::MountainRanges,
            PlanetaryFeature::DeepOceans,
            PlanetaryFeature::FloatingIslands,
            PlanetaryFeature::VastCaverns,
        ],
        PlanetType::Ocean => &[
            PlanetaryFeature::DeepOceans,
            PlanetaryFeature::FertileLowlands,
            PlanetaryFeature::MountainRanges,
            PlanetaryFeature::VastCaverns,
            PlanetaryFeature::GlacialShelves,
        ],
        PlanetType::Arid | PlanetType::Desert | PlanetType::Savannah => &[
            PlanetaryFeature::VastDeserts,
            PlanetaryFeature::MountainRanges,
            PlanetaryFeature::AncientCraters,
            PlanetaryFeature::CrystalFormations,
            PlanetaryFeature::MetalRichMantle,
        ],
        PlanetType::Arctic | PlanetType::Alpine | PlanetType::Tundra => &[
            PlanetaryFeature::GlacialShelves,
            PlanetaryFeature::VastCaverns,
            PlanetaryFeature::AncientCraters,
            PlanetaryFeature::AmmoniaClouds,
            PlanetaryFeature::MetalRichMantle,
        ],
        PlanetType::Molten => &[
            PlanetaryFeature::VolcanicFields,
            PlanetaryFeature::MetalRichMantle,
            PlanetaryFeature::AncientCraters,
            PlanetaryFeature::CrystalFormations,
        ],
        PlanetType::Toxic => &[
            PlanetaryFeature::StormSystems,
            PlanetaryFeature::VastCaverns,
            PlanetaryFeature::MethaneSeas,
            PlanetaryFeature::MetalRichMantle,
        ],
        PlanetType::Barren => &[
            PlanetaryFeature::AncientCraters,
            PlanetaryFeature::VastCaverns,
            PlanetaryFeature::CrystalFormations,
            PlanetaryFeature::MetalRichMantle,
        ],
        PlanetType::GasGiant => &[
            PlanetaryFeature::GasGiantBands,
            PlanetaryFeature::StormSystems,
            PlanetaryFeature::AmmoniaClouds,
            PlanetaryFeature::MethaneSeas,
        ],
        PlanetType::IceGiant => &[
            PlanetaryFeature::AmmoniaClouds,
            PlanetaryFeature::StormSystems,
            PlanetaryFeature::MethaneSeas,
            PlanetaryFeature::GlacialShelves,
        ],
    };

    let requested = (random_range(rng, 3) + 1) as usize;
    let mut features = Vec::with_capacity(requested);
    for _ in 0..(requested * 2) {
        let feature = pool[random_range(rng, pool.len() as u64) as usize];
        if !features.contains(&feature) {
            features.push(feature);
        }
        if features.len() == requested {
            break;
        }
    }
    features
}

fn retain_three_nearest(nearest: &mut [Option<(u64, usize)>; 3], candidate: (u64, usize)) {
    for index in 0..nearest.len() {
        if nearest[index].is_none_or(|current| candidate < current) {
            for shift in (index + 1..nearest.len()).rev() {
                nearest[shift] = nearest[shift - 1];
            }
            nearest[index] = Some(candidate);
            break;
        }
    }
}

/// Checks the closest point on a straight hyperlane segment, not just its
/// endpoints. Both systems can be outside the core while their connecting line
/// still cuts directly through it.
fn hyperlane_stays_outside_core(
    start: Position3,
    end: Position3,
    core_exclusion_radius: i64,
) -> bool {
    let start_x = start.x as f64;
    let start_y = start.y as f64;
    let delta_x = (end.x - start.x) as f64;
    let delta_y = (end.y - start.y) as f64;
    let length_squared = delta_x * delta_x + delta_y * delta_y;
    let along = if length_squared <= f64::EPSILON {
        0.0
    } else {
        (-(start_x * delta_x + start_y * delta_y) / length_squared).clamp(0.0, 1.0)
    };
    let closest_x = start_x + along * delta_x;
    let closest_y = start_y + along * delta_y;
    let core_radius = core_exclusion_radius as f64;
    closest_x * closest_x + closest_y * closest_y >= core_radius * core_radius
}

/// Adds a deterministic Prim MST using only edges that stay outside the core.
/// Returns false rather than silently inserting a forbidden cross-core route
/// when the safe candidate graph is disconnected.
fn connect_minimum_spanning_tree(
    members: &[usize],
    positions: &[Position3],
    core_exclusion_radius: i64,
    connections: &mut BTreeSet<(usize, usize)>,
) -> bool {
    if members.len() < 2 {
        return true;
    }

    let mut selected = vec![false; members.len()];
    let mut best_distance = vec![u64::MAX; members.len()];
    let mut best_parent = vec![None; members.len()];
    best_distance[0] = 0;

    for _ in 0..members.len() {
        let Some(current) = (0..members.len())
            .filter(|index| !selected[*index] && best_distance[*index] != u64::MAX)
            .min_by_key(|index| (best_distance[*index], *index))
        else {
            return false;
        };
        selected[current] = true;

        if let Some(parent) = best_parent[current] {
            let from = members[current];
            let to = members[parent];
            connections.insert((from.min(to), from.max(to)));
        }

        for target in 0..members.len() {
            if selected[target]
                || !hyperlane_stays_outside_core(
                    positions[members[current]],
                    positions[members[target]],
                    core_exclusion_radius,
                )
            {
                continue;
            }

            let distance =
                distance_squared(positions[members[current]], positions[members[target]]);
            if distance < best_distance[target]
                || (distance == best_distance[target]
                    && best_parent[target].is_none_or(|parent| current < parent))
            {
                best_distance[target] = distance;
                best_parent[target] = Some(current);
            }
        }
    }

    true
}

fn add_hyperlanes(
    graph: &mut MapGraph,
    positions: &[Position3],
    core_exclusion_radius: i64,
) -> Result<(), GalaxyError> {
    if positions.len() < 2 {
        return Ok(());
    }

    // Three local neighbours create a less chain-like network. Every candidate
    // is checked before it can become a lane, including links on opposite arms.
    let mut connections = BTreeSet::new();
    let mut nearest_neighbors = vec![[None, None, None]; positions.len()];
    for left in 0..positions.len() {
        for right in (left + 1)..positions.len() {
            if !hyperlane_stays_outside_core(
                positions[left],
                positions[right],
                core_exclusion_radius,
            ) {
                continue;
            }

            let distance = distance_squared(positions[left], positions[right]);
            retain_three_nearest(&mut nearest_neighbors[left], (distance, right));
            retain_three_nearest(&mut nearest_neighbors[right], (distance, left));
        }
    }

    for (system_index, nearest) in nearest_neighbors.into_iter().enumerate() {
        for (_, neighbor) in nearest.into_iter().flatten() {
            connections.insert((system_index.min(neighbor), system_index.max(neighbor)));
        }
    }

    // The global backbone is also core-aware. It can connect different arms by
    // following the sparse inner bridge band, but it may never cross the core.
    let all_systems = (0..positions.len()).collect::<Vec<_>>();
    let mut backbone = BTreeSet::new();
    if !connect_minimum_spanning_tree(
        &all_systems,
        positions,
        core_exclusion_radius,
        &mut backbone,
    ) {
        return Err(GalaxyError::HyperlaneNetworkDisconnected);
    }

    let mut ranked_backbone = backbone
        .iter()
        .map(|(from, to)| {
            (
                distance_squared(positions[*from], positions[*to]),
                *from,
                *to,
            )
        })
        .collect::<Vec<_>>();
    ranked_backbone.sort_unstable_by_key(|(distance, from, to)| (*distance, *from, *to));
    let highway_count = ranked_backbone.len().div_ceil(12).max(1);
    let highway_connections = ranked_backbone
        .iter()
        .rev()
        .take(highway_count)
        .map(|(_, from, to)| (*from, *to))
        .collect::<BTreeSet<_>>();
    connections.extend(backbone);

    let mut next_edge_id = 1_u32;
    for (from, to) in connections {
        if !hyperlane_stays_outside_core(positions[from], positions[to], core_exclusion_radius) {
            return Err(GalaxyError::HyperlaneNetworkDisconnected);
        }

        let distance = integer_sqrt(distance_squared(positions[from], positions[to]));
        let cost = u32::try_from(distance / 40 + 1).unwrap_or(u32::MAX).max(1);
        let mut tags = BTreeSet::from(["hyperlane".to_owned()]);
        if highway_connections.contains(&(from, to)) {
            tags.insert("highway".to_owned());
        }

        for (source, target) in [
            (NodeId((from + 1) as u32), NodeId((to + 1) as u32)),
            (NodeId((to + 1) as u32), NodeId((from + 1) as u32)),
        ] {
            graph
                .add_edge(MapEdge {
                    id: EdgeId(next_edge_id),
                    from: source,
                    to: target,
                    base_cost: cost,
                    tags: tags.clone(),
                })
                .map_err(GalaxyError::Graph)?;
            next_edge_id = next_edge_id
                .checked_add(1)
                .ok_or(GalaxyError::IdentifierOverflow)?;
        }
    }

    Ok(())
}

pub(crate) fn distance_squared(left: Position3, right: Position3) -> u64 {
    let dx = i128::from(left.x) - i128::from(right.x);
    let dy = i128::from(left.y) - i128::from(right.y);
    u64::try_from(dx * dx + dy * dy).unwrap_or(u64::MAX)
}

fn integer_sqrt(value: u64) -> u64 {
    if value < 2 {
        return value;
    }

    let mut estimate = value;
    let mut next = estimate.div_ceil(2);
    while next < estimate {
        estimate = next;
        next = (estimate + value / estimate) / 2;
    }
    estimate
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GalaxyError {
    InvalidSystemCount(usize),
    ShapeRequiresLargerGalaxy {
        shape: GalaxyShape,
        minimum: usize,
        actual: usize,
    },
    IdentifierOverflow,
    SpatialPackingFailed {
        placed: usize,
        requested: usize,
    },
    HyperlaneNetworkDisconnected,
    Graph(GraphError),
}

impl std::fmt::Display for GalaxyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSystemCount(count) => write!(
                formatter,
                "galaxy system count must be between {MIN_SYSTEM_COUNT} and {MAX_SYSTEM_COUNT}, got {count}"
            ),
            Self::ShapeRequiresLargerGalaxy {
                shape,
                minimum,
                actual,
            } => write!(
                formatter,
                "{} galaxies require at least {minimum} systems at named sizes; got {actual}",
                shape.label()
            ),
            Self::IdentifierOverflow => formatter.write_str("galaxy identifier overflow"),
            Self::SpatialPackingFailed { placed, requested } => write!(
                formatter,
                "could not place all star systems without overlap: placed {placed} of {requested}"
            ),
            Self::HyperlaneNetworkDisconnected => formatter.write_str(
                "could not connect every star system without crossing the galactic core",
            ),
            Self::Graph(error) => write!(formatter, "galaxy graph error: {error:?}"),
        }
    }
}

impl std::error::Error for GalaxyError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn positions(galaxy: &Galaxy) -> Vec<Position3> {
        galaxy
            .systems()
            .iter()
            .map(|system| {
                galaxy
                    .graph()
                    .nodes()
                    .get(&system.id)
                    .and_then(|node| node.position)
                    .expect("generated system has a position")
            })
            .collect()
    }

    #[test]
    fn galaxy_shapes_require_their_documented_minimum_sizes() {
        assert_eq!(GalaxyShape::Elliptical.minimum_system_count(), 200);
        assert_eq!(GalaxyShape::Ring.minimum_system_count(), 200);
        assert_eq!(GalaxyShape::Spiral2.minimum_system_count(), 200);
        assert_eq!(GalaxyShape::BarredSpiral.minimum_system_count(), 200);
        assert_eq!(GalaxyShape::Spiral3.minimum_system_count(), 400);
        assert_eq!(GalaxyShape::Spiral4.minimum_system_count(), 600);
        assert_eq!(GalaxyShape::Starburst.minimum_system_count(), 600);
        assert_eq!(GalaxyShape::Cartwheel.minimum_system_count(), 600);
        assert_eq!(GalaxyShape::Spoked.minimum_system_count(), 600);
        assert_eq!(GalaxyShape::Spiral6.minimum_system_count(), 800);
    }

    #[test]
    fn shape_minimums_are_enforced_by_generator_but_custom_small_maps_remain_available() {
        assert!(matches!(
            Galaxy::generate_with_shape(17, 799, GalaxyShape::Spiral6),
            Err(GalaxyError::ShapeRequiresLargerGalaxy {
                shape: GalaxyShape::Spiral6,
                minimum: 800,
                actual: 799
            })
        ));
        assert!(
            Galaxy::generate_with_shape(17, 100, GalaxyShape::Spiral6).is_ok(),
            "custom maps below the named size ladder remain flexible"
        );
        assert!(
            Galaxy::generate_with_shape(17, 800, GalaxyShape::Spiral6).is_ok(),
            "the minimum named size for six-arm spirals is valid"
        );
    }

    #[test]
    fn named_galaxy_sizes_match_the_documented_system_ladder() {
        assert_eq!(GalaxySize::Tiny.system_count(), Some(200));
        assert_eq!(GalaxySize::Small.system_count(), Some(400));
        assert_eq!(GalaxySize::Medium.system_count(), Some(600));
        assert_eq!(GalaxySize::Large.system_count(), Some(800));
        assert_eq!(GalaxySize::VeryLarge.system_count(), Some(1_000));
        assert_eq!(GalaxySize::Custom.system_count(), None);
        assert_eq!(GalaxySize::from_system_count(1_500), GalaxySize::Custom);
    }

    #[test]
    fn galaxy_world_radius_scales_with_square_root_of_system_count() {
        let base = Galaxy::generate_with_shape(10, DEFAULT_SYSTEM_COUNT, GalaxyShape::Spiral2)
            .expect("base galaxy");
        let four_times =
            Galaxy::generate_with_shape(10, DEFAULT_SYSTEM_COUNT * 4, GalaxyShape::Spiral2)
                .expect("larger galaxy");

        assert_eq!(base.radius(), 1_000);
        assert!(
            (1_990..=2_010).contains(&four_times.radius()),
            "four times as many systems should double the radius, got {}",
            four_times.radius()
        );
        assert_eq!(
            four_times.core_exclusion_radius(),
            base.core_exclusion_radius() * 2
        );
    }

    #[test]
    fn same_seed_and_shape_generate_identical_galaxies() {
        let left = Galaxy::generate_with_shape(12345, DEFAULT_SYSTEM_COUNT, GalaxyShape::Spiral4)
            .expect("valid galaxy");
        let right = Galaxy::generate_with_shape(12345, DEFAULT_SYSTEM_COUNT, GalaxyShape::Spiral4)
            .expect("valid galaxy");
        assert_eq!(left, right);
    }

    #[test]
    fn different_seeds_generate_different_galaxies() {
        let left = Galaxy::generate(12345, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let right = Galaxy::generate(54321, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        assert_ne!(left, right);
    }

    #[test]
    fn every_galaxy_shape_generates_distinct_spaced_positions() {
        for shape in GalaxyShape::ALL {
            let system_count = 180_usize.max(shape.minimum_system_count());
            let galaxy = Galaxy::generate_with_shape(8080, system_count, shape)
                .unwrap_or_else(|error| panic!("{shape:?} generation failed: {error}"));
            let positions = positions(&galaxy);
            assert_eq!(galaxy.shape(), shape);

            for (left_index, left_position) in positions.iter().enumerate() {
                for (right_index, right_position) in
                    positions.iter().enumerate().skip(left_index + 1)
                {
                    let dx = (left_position.x - right_position.x).abs();
                    let dy = (left_position.y - right_position.y).abs();
                    assert!(
                        !systems_too_close(i128::from(dx), i128::from(dy)),
                        "{shape:?} has systems closer than the {MIN_SYSTEM_SPACING}-unit minimum at indexes {left_index} and {right_index}"
                    );
                    assert!(
                        position_is_outside_core(*left_position, galaxy.core_exclusion_radius()),
                        "{shape:?} placed a system inside the central exclusion zone"
                    );
                }
            }
        }
    }

    #[test]
    fn spiral_galaxy_places_a_sparse_connector_band_outside_the_core() {
        let galaxy =
            Galaxy::generate_with_shape(31415, 400, GalaxyShape::Spiral3).expect("spiral galaxy");
        let positions = positions(&galaxy);
        let connector_radius = galaxy.radius() as f64 * 0.16;
        let connector_tolerance = galaxy.radius() as f64 * 0.045;
        let connector_systems = positions
            .iter()
            .filter(|position| {
                let radius = (position.x as f64).hypot(position.y as f64);
                (radius - connector_radius).abs() <= connector_tolerance
            })
            .count();

        assert!(
            connector_systems >= 6,
            "the spiral arms need a small inner connector band outside the core; found {connector_systems} systems"
        );
        assert!(
            positions.iter().all(|position| {
                position_is_outside_core(*position, galaxy.core_exclusion_radius())
            }),
            "the connector band must never place a system inside the central exclusion zone"
        );
    }

    #[test]
    fn hyperlanes_use_local_neighbors_with_a_sparse_global_backbone() {
        let galaxy =
            Galaxy::generate_with_shape(31415, 400, GalaxyShape::Spiral3).expect("spiral galaxy");
        let highway_edges = galaxy
            .graph()
            .edges()
            .values()
            .filter(|edge| edge.tags.contains("highway"))
            .count();
        let all_edges = galaxy.graph().edges().len();
        let positions = positions(&galaxy);
        let longest_lane = galaxy
            .graph()
            .edges()
            .values()
            .filter(|edge| edge.from < edge.to)
            .map(|edge| {
                let from = positions[(edge.from.0 - 1) as usize];
                let to = positions[(edge.to.0 - 1) as usize];
                integer_sqrt(distance_squared(from, to))
            })
            .max()
            .unwrap_or(0);

        assert!(
            longest_lane < galaxy.radius() as u64 / 3,
            "a generated route should not jump across a huge empty part of the galaxy; longest lane was {longest_lane}"
        );
        assert_eq!(highway_edges % 2, 0, "highways are bidirectional");
        assert!(
            highway_edges > 0,
            "the global backbone needs a few strategic highways"
        );
        assert!(
            highway_edges < all_edges / 4,
            "highways should remain a sparse subset of all hyperlanes"
        );
        assert!(
            all_edges > galaxy.systems().len() * 3,
            "three-neighbor links should form a varied local network"
        );
    }

    #[test]
    fn hyperlanes_never_cross_the_empty_galactic_core_for_any_shape() {
        for shape in GalaxyShape::ALL {
            let count = shape.minimum_system_count().max(400);
            let galaxy = Galaxy::generate_with_shape(20261222, count, shape)
                .unwrap_or_else(|error| panic!("{shape:?} route generation failed: {error}"));
            let positions = positions(&galaxy);

            for edge in galaxy
                .graph()
                .edges()
                .values()
                .filter(|edge| edge.from < edge.to)
            {
                let from = positions[(edge.from.0 - 1) as usize];
                let to = positions[(edge.to.0 - 1) as usize];
                assert!(
                    hyperlane_stays_outside_core(from, to, galaxy.core_exclusion_radius()),
                    "{shape:?} hyperlane {:?} -> {:?} passes through the galactic core",
                    edge.from,
                    edge.to
                );
            }
        }
    }

    #[test]
    fn minimum_system_spacing_rejects_too_close_centers() {
        assert!(systems_too_close(0, 0));
        assert!(systems_too_close(39, 0));
        assert!(!systems_too_close(40, 0));
        assert!(systems_too_close(24, 30));
        assert!(!systems_too_close(24, 32));
    }

    #[test]
    fn no_galaxy_shape_places_systems_inside_the_central_exclusion_zone() {
        for shape in GalaxyShape::ALL {
            let galaxy = Galaxy::generate_with_shape(4411, 180, shape)
                .unwrap_or_else(|error| panic!("{shape:?} generation failed: {error}"));
            for position in positions(&galaxy) {
                assert!(
                    position_is_outside_core(position, galaxy.core_exclusion_radius()),
                    "{shape:?} spawned inside the core"
                );
            }
        }
    }

    #[test]
    fn elliptical_galaxy_is_round() {
        let galaxy = Galaxy::generate_with_shape(2468, 400, GalaxyShape::Elliptical)
            .expect("elliptical galaxy should generate");
        let positions = positions(&galaxy);
        let sample_count = positions.len() as f64;
        let mean_x = positions.iter().map(|p| p.x as f64).sum::<f64>() / sample_count;
        let mean_y = positions.iter().map(|p| p.y as f64).sum::<f64>() / sample_count;
        let variance_x = positions
            .iter()
            .map(|p| (p.x as f64 - mean_x).powi(2))
            .sum::<f64>()
            / sample_count;
        let variance_y = positions
            .iter()
            .map(|p| (p.y as f64 - mean_y).powi(2))
            .sum::<f64>()
            / sample_count;
        let covariance = positions
            .iter()
            .map(|p| (p.x as f64 - mean_x) * (p.y as f64 - mean_y))
            .sum::<f64>()
            / sample_count;
        let discriminant = ((variance_x - variance_y).powi(2) + 4.0 * covariance.powi(2)).sqrt();
        let major_variance = (variance_x + variance_y + discriminant) * 0.5;
        let minor_variance = (variance_x + variance_y - discriminant) * 0.5;
        let axis_ratio = (major_variance / minor_variance).sqrt();

        assert!(
            (0.78..=1.28).contains(&axis_ratio),
            "elliptical galaxy should be circular, got {axis_ratio}"
        );
    }

    #[test]
    fn ring_galaxy_keeps_a_clear_central_hole() {
        let galaxy =
            Galaxy::generate_with_shape(97531, 400, GalaxyShape::Ring).expect("ring galaxy");
        let positions = positions(&galaxy);
        let systems_in_core = positions
            .iter()
            .filter(|position| {
                distance_squared(**position, Position3 { x: 0, y: 0, z: 0 })
                    < (galaxy.radius() as u64 / 3).pow(2)
            })
            .count();

        assert!(
            systems_in_core < positions.len() / 4,
            "ring galaxy should not fill its central region ({systems_in_core} systems)"
        );
    }

    #[test]
    fn every_system_is_reachable_through_hyperlanes() {
        let galaxy = Galaxy::generate(42, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let start = NodeId(1);

        for system in galaxy.systems() {
            let path = galaxy
                .graph()
                .shortest_path(start, system.id, &BTreeMap::new())
                .expect("valid graph search");
            assert!(path.is_some(), "{} should be reachable", system.name);
        }
    }

    #[test]
    fn generated_planets_have_unique_orbits_and_detailed_world_data() {
        let galaxy = Galaxy::generate(42, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let mut planet_ids = BTreeSet::new();
        let mut moon_ids = BTreeSet::new();

        assert_eq!(galaxy.systems().len(), DEFAULT_SYSTEM_COUNT);
        assert!(galaxy.total_planets() >= DEFAULT_SYSTEM_COUNT * 2);
        assert!(galaxy.total_moons() > 0);
        assert!(galaxy.habitable_planets() >= 2);

        for system in galaxy.systems() {
            assert!((1..=3).contains(&system.stellar_components));
            let mut previous_orbit = 0;
            for planet in &system.planets {
                assert!(planet_ids.insert(planet.id));
                assert!(planet.orbital_distance > previous_orbit);
                previous_orbit = planet.orbital_distance;
                assert!(!planet.features.is_empty());
            }
            assert_eq!(
                system.asteroid_belts as usize,
                system.asteroid_belt_orbits.len()
            );
            assert!(
                system
                    .asteroid_belt_orbits
                    .windows(2)
                    .all(|pair| pair[0] < pair[1])
            );
            for belt_orbit in &system.asteroid_belt_orbits {
                assert!(system.planets.windows(2).any(|pair| {
                    pair[0].orbital_distance < *belt_orbit && *belt_orbit < pair[1].orbital_distance
                }));
            }
            for planet in &system.planets {
                let mut previous_moon_orbit = 0;
                for moon in &planet.moons {
                    assert!(moon_ids.insert(moon.id));
                    assert!(moon.orbital_distance > previous_moon_orbit);
                    previous_moon_orbit = moon.orbital_distance;
                }
            }
        }
        galaxy.graph().validate().expect("graph indexes are valid");
    }

    #[test]
    fn maximum_system_count_generates_valid_galaxies_for_every_shape() {
        for shape in GalaxyShape::ALL {
            let galaxy = Galaxy::generate_with_shape(2026, MAX_SYSTEM_COUNT, shape).unwrap_or_else(
                |error| panic!("{shape:?} maximum-size generation failed: {error}"),
            );
            assert_eq!(galaxy.systems().len(), MAX_SYSTEM_COUNT);
            assert!(galaxy.total_planets() >= MAX_SYSTEM_COUNT * 2);
            assert!(galaxy.graph().edges().len() >= (MAX_SYSTEM_COUNT - 1) * 2);
            galaxy.graph().validate().expect("large graph is valid");

            let path = galaxy
                .graph()
                .shortest_path(NodeId(1), NodeId(MAX_SYSTEM_COUNT as u32), &BTreeMap::new())
                .expect("large graph search succeeds");
            assert!(path.is_some(), "{shape:?} last system must be reachable");
        }
    }

    #[test]
    fn invalid_system_counts_are_rejected() {
        assert!(matches!(
            Galaxy::generate(42, MIN_SYSTEM_COUNT - 1),
            Err(GalaxyError::InvalidSystemCount(_))
        ));
        assert!(matches!(
            Galaxy::generate(42, MAX_SYSTEM_COUNT + 1),
            Err(GalaxyError::InvalidSystemCount(_))
        ));
    }
}
