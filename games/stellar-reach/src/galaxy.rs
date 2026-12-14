use std::collections::{BTreeMap, BTreeSet};

use moltke_core::{
    DeterministicRng, EdgeId, GraphError, MapEdge, MapGraph, MapNode, NodeId, Position3,
};

pub const DEFAULT_SYSTEM_COUNT: usize = 80;
pub const MIN_SYSTEM_COUNT: usize = 8;
pub const MAX_SYSTEM_COUNT: usize = 1_500;
pub const MIN_SYSTEM_SPACING: i64 = 20;

const GALAXY_RADIUS: f64 = 1_000.0;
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
    pub planets: Vec<Planet>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Galaxy {
    seed: u64,
    shape: GalaxyShape,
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

        let mut rng = DeterministicRng::seeded(seed);
        let positions = generate_positions(&mut rng, shape, system_count)?;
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
            let asteroid_belts = if random_range(&mut rng, 100) < 28 {
                (random_range(&mut rng, 2) + 1) as u8
            } else {
                0
            };

            let planet_count = (random_range(&mut rng, 7) + 2) as usize;
            let mut planets = Vec::with_capacity(planet_count);
            for (planet_index, roman) in PLANET_ROMAN_NUMERALS.iter().take(planet_count).enumerate()
            {
                let planet_type = generate_planet_type(&mut rng, planet_index);
                let in_habitable_orbit = (1..=4).contains(&planet_index);
                let habitable = planet_type.is_habitable_candidate()
                    && in_habitable_orbit
                    && random_range(&mut rng, 100) < star_class.habitable_zone_chance();

                let orbital_jitter = random_signed(&mut rng, 6);
                let orbital_distance = 100_i64 + (planet_index as i64 * 52) + orbital_jitter;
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

            systems.push(StarSystem {
                id: NodeId(system_number),
                name,
                star_class,
                stellar_components,
                asteroid_belts,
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

        add_hyperlanes(&mut graph, &positions)?;
        graph.validate().map_err(GalaxyError::Graph)?;

        Ok(Self {
            seed,
            shape,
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

fn random_unit(rng: &mut DeterministicRng) -> f64 {
    random_range(rng, 1_000_001) as f64 / 1_000_000.0
}

fn random_signed(rng: &mut DeterministicRng, magnitude: i64) -> i64 {
    random_range(rng, (magnitude * 2 + 1) as u64) as i64 - magnitude
}

fn random_angle(rng: &mut DeterministicRng) -> f64 {
    random_unit(rng) * std::f64::consts::TAU
}

fn polar_point(radius: f64, angle: f64) -> (f64, f64) {
    (radius * angle.cos(), radius * angle.sin())
}

fn random_disk_point(rng: &mut DeterministicRng) -> (f64, f64) {
    let radius = GALAXY_RADIUS * random_unit(rng).sqrt();
    polar_point(radius, random_angle(rng))
}

fn random_core_point(rng: &mut DeterministicRng, radius_fraction: f64) -> (f64, f64) {
    let radius = GALAXY_RADIUS * radius_fraction * random_unit(rng).sqrt();
    polar_point(radius, random_angle(rng))
}

fn spiral_point(
    rng: &mut DeterministicRng,
    arms: u64,
    winding_turns: f64,
    arm_width: f64,
    core_fraction: u64,
    field_fraction: u64,
) -> (f64, f64) {
    let choice = random_range(rng, 100);
    if choice < core_fraction {
        return random_core_point(rng, 0.22);
    }
    if choice < core_fraction + field_fraction {
        return random_disk_point(rng);
    }

    let arm = random_range(rng, arms);
    let radial_fraction = 0.12 + random_unit(rng).sqrt() * 0.84;
    let radius = GALAXY_RADIUS * radial_fraction;
    let arm_offset = (arm as f64 / arms as f64) * std::f64::consts::TAU;
    let winding = winding_turns * std::f64::consts::TAU * radial_fraction;
    let width = arm_width * (0.45 + (1.0 - radial_fraction) * 0.85);
    let angular_noise = (random_unit(rng) * 2.0 - 1.0) * width;
    polar_point(radius, arm_offset + winding + angular_noise)
}

fn sample_position(rng: &mut DeterministicRng, shape: GalaxyShape) -> Position3 {
    let (x, y) = match shape {
        GalaxyShape::Elliptical => {
            // A centrally concentrated, flattened stellar halo rather than a uniform disk.
            let radial_fraction = random_unit(rng).powf(0.82);
            let (x, y) = polar_point(GALAXY_RADIUS * radial_fraction, random_angle(rng));
            (x * 1.36, y * 0.76)
        }
        GalaxyShape::Ring => {
            if random_range(rng, 100) < 12 {
                random_core_point(rng, 0.22)
            } else {
                let radius = GALAXY_RADIUS * (0.72 + (random_unit(rng) - 0.5) * 0.20);
                polar_point(radius, random_angle(rng))
            }
        }
        GalaxyShape::Spiral2 => spiral_point(rng, 2, 2.15, 0.095, 12, 12),
        GalaxyShape::Spiral3 => spiral_point(rng, 3, 2.25, 0.080, 12, 13),
        GalaxyShape::Spiral4 => spiral_point(rng, 4, 2.35, 0.068, 12, 14),
        GalaxyShape::Spiral6 => spiral_point(rng, 6, 2.45, 0.055, 12, 15),
        GalaxyShape::BarredSpiral => {
            if random_range(rng, 100) < 34 {
                let bar_x = (random_unit(rng) * 2.0 - 1.0) * GALAXY_RADIUS * 0.38;
                let bar_y = (random_unit(rng) * 2.0 - 1.0) * GALAXY_RADIUS * 0.065;
                let (sin, cos) = 0.22_f64.sin_cos();
                (bar_x * cos - bar_y * sin, bar_x * sin + bar_y * cos)
            } else {
                spiral_point(rng, 2, 1.95, 0.105, 10, 9)
            }
        }
        GalaxyShape::Starburst => {
            let choice = random_range(rng, 100);
            if choice < 15 {
                random_core_point(rng, 0.20)
            } else if choice < 28 {
                random_disk_point(rng)
            } else {
                // Several narrow, gently curving rays make the starburst distinct from a spiral.
                let arm = random_range(rng, 8);
                let radial_fraction = 0.10 + random_unit(rng).sqrt() * 0.88;
                let radius = GALAXY_RADIUS * radial_fraction;
                let angle = arm as f64 * std::f64::consts::TAU / 8.0
                    + radial_fraction * 0.82
                    + (random_unit(rng) * 2.0 - 1.0) * 0.075;
                polar_point(radius, angle)
            }
        }
        GalaxyShape::Cartwheel => {
            let choice = random_range(rng, 100);
            if choice < 8 {
                random_core_point(rng, 0.18)
            } else if choice < 70 {
                let radius = GALAXY_RADIUS * (0.70 + (random_unit(rng) - 0.5) * 0.20);
                polar_point(radius, random_angle(rng))
            } else {
                spiral_point(rng, 3, 2.0, 0.075, 0, 4)
            }
        }
        GalaxyShape::Spoked => {
            let choice = random_range(rng, 100);
            if choice < 14 {
                random_core_point(rng, 0.20)
            } else if choice < 23 {
                random_disk_point(rng)
            } else {
                let spoke = random_range(rng, 6);
                let radius = GALAXY_RADIUS * (0.12 + random_unit(rng) * 0.84);
                let base_angle = spoke as f64 * std::f64::consts::TAU / 6.0;
                let noise = (random_unit(rng) * 2.0 - 1.0) * 0.055;
                polar_point(radius, base_angle + noise)
            }
        }
    };

    Position3 {
        x: x.round() as i64,
        y: y.round() as i64,
        z: random_signed(rng, 18),
    }
}

fn cell_for(position: Position3) -> (i64, i64) {
    (
        position.x.div_euclid(MIN_SYSTEM_SPACING),
        position.y.div_euclid(MIN_SYSTEM_SPACING),
    )
}

fn position_is_clear(
    position: Position3,
    buckets: &BTreeMap<(i64, i64), Vec<usize>>,
    positions: &[Position3],
) -> bool {
    let (cell_x, cell_y) = cell_for(position);
    let minimum_distance_squared = (MIN_SYSTEM_SPACING * MIN_SYSTEM_SPACING) as i128;

    for offset_x in -1..=1 {
        for offset_y in -1..=1 {
            let Some(indices) = buckets.get(&(cell_x + offset_x, cell_y + offset_y)) else {
                continue;
            };
            for index in indices {
                let existing = positions[*index];
                let dx = i128::from(position.x) - i128::from(existing.x);
                let dy = i128::from(position.y) - i128::from(existing.y);
                if dx * dx + dy * dy < minimum_distance_squared {
                    return false;
                }
            }
        }
    }

    true
}

fn generate_positions(
    rng: &mut DeterministicRng,
    shape: GalaxyShape,
    count: usize,
) -> Result<Vec<Position3>, GalaxyError> {
    let mut positions = Vec::with_capacity(count);
    let mut buckets: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();

    for _ in 0..count {
        let mut accepted = None;
        for _ in 0..MAX_PLACEMENT_ATTEMPTS {
            let candidate = sample_position(rng, shape);
            if position_is_clear(candidate, &buckets, &positions) {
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

fn retain_two_nearest(nearest: &mut [Option<(u64, usize)>; 2], candidate: (u64, usize)) {
    if nearest[0].is_none_or(|current| candidate < current) {
        nearest[1] = nearest[0];
        nearest[0] = Some(candidate);
    } else if nearest[1].is_none_or(|current| candidate < current) {
        nearest[1] = Some(candidate);
    }
}

fn add_hyperlanes(graph: &mut MapGraph, positions: &[Position3]) -> Result<(), GalaxyError> {
    let count = positions.len();
    let mut nearest_neighbors = vec![[None, None]; count];

    // Keep only two nearest neighbors per system rather than sorting every possible edge.
    for from in 0..count {
        for to in (from + 1)..count {
            let distance = distance_squared(positions[from], positions[to]);
            retain_two_nearest(&mut nearest_neighbors[from], (distance, to));
            retain_two_nearest(&mut nearest_neighbors[to], (distance, from));
        }
    }

    let mut connections = BTreeSet::new();
    for (from, nearest) in nearest_neighbors.into_iter().enumerate() {
        for (_, to) in nearest.into_iter().flatten() {
            connections.insert((from.min(to), from.max(to)));
        }
    }

    // Dense Prim's algorithm creates a minimum spanning tree without materializing all edges.
    let mut selected = vec![false; count];
    let mut best_distance = vec![u64::MAX; count];
    let mut best_parent = vec![None; count];
    best_distance[0] = 0;

    for _ in 0..count {
        let current = (0..count)
            .filter(|index| !selected[*index])
            .min_by_key(|index| (best_distance[*index], *index))
            .expect("a spanning-tree iteration always has an unselected system");

        selected[current] = true;
        if let Some(parent) = best_parent[current] {
            connections.insert((current.min(parent), current.max(parent)));
        }

        for target in 0..count {
            if selected[target] {
                continue;
            }

            let distance = distance_squared(positions[current], positions[target]);
            if distance < best_distance[target]
                || (distance == best_distance[target]
                    && best_parent[target].is_none_or(|parent| current < parent))
            {
                best_distance[target] = distance;
                best_parent[target] = Some(current);
            }
        }
    }

    let mut next_edge_id = 1_u32;
    for (from, to) in connections {
        let distance = integer_sqrt(distance_squared(positions[from], positions[to]));
        let cost = u32::try_from(distance / 40 + 1).unwrap_or(u32::MAX).max(1);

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
                    tags: BTreeSet::from(["hyperlane".to_owned()]),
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
    IdentifierOverflow,
    SpatialPackingFailed { placed: usize, requested: usize },
    Graph(GraphError),
}

impl std::fmt::Display for GalaxyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSystemCount(count) => write!(
                formatter,
                "galaxy system count must be between {MIN_SYSTEM_COUNT} and {MAX_SYSTEM_COUNT}, got {count}"
            ),
            Self::IdentifierOverflow => formatter.write_str("galaxy identifier overflow"),
            Self::SpatialPackingFailed { placed, requested } => write!(
                formatter,
                "could not place all star systems without overlap: placed {placed} of {requested}"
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
            let galaxy = Galaxy::generate_with_shape(8080, 180, shape)
                .unwrap_or_else(|error| panic!("{shape:?} generation failed: {error}"));
            let positions = positions(&galaxy);
            assert_eq!(galaxy.shape(), shape);

            for (left_index, left_position) in positions.iter().enumerate() {
                for (right_index, right_position) in
                    positions.iter().enumerate().skip(left_index + 1)
                {
                    let distance = distance_squared(*left_position, *right_position);
                    assert!(
                        distance >= (MIN_SYSTEM_SPACING * MIN_SYSTEM_SPACING) as u64,
                        "{shape:?} has overlapping systems at indexes {left_index} and {right_index}"
                    );
                }
            }
        }
    }

    #[test]
    fn elliptical_galaxy_has_a_visible_flattened_profile() {
        let galaxy = Galaxy::generate_with_shape(2468, 400, GalaxyShape::Elliptical)
            .expect("elliptical galaxy should generate");
        let positions = positions(&galaxy);
        let mean_x = positions.iter().map(|p| p.x as f64).sum::<f64>() / positions.len() as f64;
        let mean_y = positions.iter().map(|p| p.y as f64).sum::<f64>() / positions.len() as f64;
        let variance_x = positions
            .iter()
            .map(|p| (p.x as f64 - mean_x).powi(2))
            .sum::<f64>()
            / positions.len() as f64;
        let variance_y = positions
            .iter()
            .map(|p| (p.y as f64 - mean_y).powi(2))
            .sum::<f64>()
            / positions.len() as f64;
        let axis_ratio = (variance_x / variance_y).sqrt();

        assert!(
            (1.45..=2.15).contains(&axis_ratio),
            "elliptical galaxy axis ratio should be visible, got {axis_ratio}"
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
                    < (GALAXY_RADIUS as u64 / 3).pow(2)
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
