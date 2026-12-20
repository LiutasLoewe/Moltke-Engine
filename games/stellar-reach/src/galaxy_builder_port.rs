//! Experimental Rust port of the MIT-licensed GalaxyBuilder generation approach.
//! Original project: https://github.com/guilhermehenschel/GalaxyBuilder
//! Copyright (c) 2025 Galaxy Builder Team. See GALAXY_BUILDER_LICENSE.txt.
//!
//! This module is deliberately isolated from Stellar Reach's production generator.
//! It provides a comparable implementation for tests and visual evaluation.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use moltke_core::DeterministicRng;

const TAU: f64 = std::f64::consts::TAU;
const MAX_ATTEMPTS_PER_SYSTEM: usize = 8_000;
pub const PORT_MIN_SYSTEM_COUNT: usize = 8;
pub const PORT_MAX_SYSTEM_COUNT: usize = 1_500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortGalaxyShape {
    Spiral,
    Elliptical,
    Ring,
    Cluster,
}

impl PortGalaxyShape {
    pub const ALL: [Self; 4] = [Self::Spiral, Self::Elliptical, Self::Ring, Self::Cluster];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Spiral => "Spiral",
            Self::Elliptical => "Elliptical",
            Self::Ring => "Ring",
            Self::Cluster => "Cluster",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortGenerationParameters {
    pub system_count: usize,
    pub shape: PortGalaxyShape,
    pub width: f64,
    pub height: f64,
    pub spiral_arms: u32,
    pub spiral_tightness: f64,
    pub core_radius: f64,
    pub edge_radius: f64,
    pub minimum_system_spacing: f64,
    pub maximum_lane_distance: f64,
    /// A zero seed requests a new seed. Any non-zero seed is reproducible.
    pub seed: u64,
}

impl Default for PortGenerationParameters {
    fn default() -> Self {
        Self {
            system_count: 300,
            shape: PortGalaxyShape::Spiral,
            width: 4_000.0,
            height: 4_000.0,
            spiral_arms: 4,
            spiral_tightness: 0.5,
            core_radius: 0.15,
            edge_radius: 0.88,
            minimum_system_spacing: 20.0,
            maximum_lane_distance: 360.0,
            seed: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortStarType {
    RedDwarf,
    YellowStar,
    BlueStar,
    WhiteDwarf,
    RedGiant,
    NeutronStar,
    BlackHole,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortSystemSize {
    Small,
    Medium,
    Large,
    Huge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortPlanetType {
    Rocky,
    Desert,
    Ocean,
    Frozen,
    GasGiant,
    IceGiant,
    Volcanic,
    Toxic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortPlanet {
    pub name: String,
    pub planet_type: PortPlanetType,
    pub size_earth_radii: f64,
    pub mass_earth_masses: f64,
    pub moons: u32,
    pub orbital_radius_au: f64,
    pub minimum_temperature_kelvin: f64,
    pub maximum_temperature_kelvin: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortStarSystem {
    pub id: u32,
    pub name: String,
    pub position: PortPosition,
    pub star_type: PortStarType,
    pub size: PortSystemSize,
    pub planets: Vec<PortPlanet>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortTravelLane {
    pub id: u32,
    pub from_system: u32,
    pub to_system: u32,
    pub distance: f64,
    /// Backbone lanes are added by the Rust port to guarantee graph connectivity.
    pub is_backbone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortGalaxy {
    pub seed: u64,
    pub parameters: PortGenerationParameters,
    pub systems: Vec<PortStarSystem>,
    pub travel_lanes: Vec<PortTravelLane>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortGenerationError {
    InvalidSystemCount(usize),
    InvalidParameter(&'static str),
    PlacementFailed { placed: usize, requested: usize },
}

impl fmt::Display for PortGenerationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSystemCount(count) => write!(
                formatter,
                "system count {count} is outside {PORT_MIN_SYSTEM_COUNT}..={PORT_MAX_SYSTEM_COUNT}"
            ),
            Self::InvalidParameter(name) => write!(formatter, "invalid generation parameter: {name}"),
            Self::PlacementFailed { placed, requested } => write!(
                formatter,
                "could place only {placed} of {requested} requested star systems without overlap"
            ),
        }
    }
}

impl std::error::Error for PortGenerationError {}

/// Standalone experimental generator; it does not replace Galaxy::generate.
pub struct GalaxyBuilderPortGenerator;

impl GalaxyBuilderPortGenerator {
    pub fn generate(
        parameters: PortGenerationParameters,
    ) -> Result<PortGalaxy, PortGenerationError> {
        validate_parameters(parameters)?;

        let seed = if parameters.seed == 0 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64
        } else {
            parameters.seed
        };
        let mut rng = DeterministicRng::seeded(seed);
        let positions = generate_positions(&mut rng, parameters)?;
        let mut systems = Vec::with_capacity(parameters.system_count);

        for (index, position) in positions.into_iter().enumerate() {
            let id = u32::try_from(index + 1)
                .map_err(|_| PortGenerationError::InvalidParameter("system_count"))?;
            let name = format!("System_{id}");
            let star_type = generate_star_type(&mut rng);
            let size = generate_system_size(&mut rng);
            let planets = generate_planets(&mut rng, &name, size);
            systems.push(PortStarSystem {
                id,
                name,
                position,
                star_type,
                size,
                planets,
            });
        }

        let travel_lanes = generate_travel_lanes(&mut rng, &systems, parameters);
        Ok(PortGalaxy {
            seed,
            parameters,
            systems,
            travel_lanes,
        })
    }
}

fn validate_parameters(
    parameters: PortGenerationParameters,
) -> Result<(), PortGenerationError> {
    if !(PORT_MIN_SYSTEM_COUNT..=PORT_MAX_SYSTEM_COUNT).contains(&parameters.system_count) {
        return Err(PortGenerationError::InvalidSystemCount(parameters.system_count));
    }
    if !parameters.width.is_finite()
        || !parameters.height.is_finite()
        || parameters.width < 100.0
        || parameters.height < 100.0
    {
        return Err(PortGenerationError::InvalidParameter("width/height"));
    }
    if !(1..=12).contains(&parameters.spiral_arms) {
        return Err(PortGenerationError::InvalidParameter("spiral_arms"));
    }
    if !parameters.spiral_tightness.is_finite()
        || !(0.0..=3.0).contains(&parameters.spiral_tightness)
    {
        return Err(PortGenerationError::InvalidParameter("spiral_tightness"));
    }
    if !parameters.core_radius.is_finite()
        || !(0.0..=0.9).contains(&parameters.core_radius)
    {
        return Err(PortGenerationError::InvalidParameter("core_radius"));
    }
    if !parameters.edge_radius.is_finite()
        || parameters.edge_radius <= parameters.core_radius
        || parameters.edge_radius > 1.0
        || parameters.edge_radius < 0.61
    {
        return Err(PortGenerationError::InvalidParameter("edge_radius"));
    }
    if !parameters.minimum_system_spacing.is_finite()
        || parameters.minimum_system_spacing <= 0.0
        || parameters.minimum_system_spacing > parameters.width.min(parameters.height) * 0.1
    {
        return Err(PortGenerationError::InvalidParameter(
            "minimum_system_spacing",
        ));
    }
    if !parameters.maximum_lane_distance.is_finite()
        || parameters.maximum_lane_distance <= 0.0
    {
        return Err(PortGenerationError::InvalidParameter(
            "maximum_lane_distance",
        ));
    }
    Ok(())
}

#[derive(Default)]
struct SpatialIndex {
    cells: BTreeMap<(i64, i64), Vec<usize>>,
}

impl SpatialIndex {
    fn cell_for(position: PortPosition, cell_size: f64) -> (i64, i64) {
        (
            (position.x / cell_size).floor() as i64,
            (position.y / cell_size).floor() as i64,
        )
    }

    fn is_clear(
        &self,
        position: PortPosition,
        positions: &[PortPosition],
        minimum_spacing: f64,
    ) -> bool {
        let cell_size = minimum_spacing;
        let (cell_x, cell_y) = Self::cell_for(position, cell_size);
        let minimum_distance_squared = minimum_spacing * minimum_spacing;

        for offset_x in -1..=1 {
            for offset_y in -1..=1 {
                let Some(indices) = self.cells.get(&(cell_x + offset_x, cell_y + offset_y))
                else {
                    continue;
                };
                for index in indices {
                    let existing = positions[*index];
                    let dx = position.x - existing.x;
                    let dy = position.y - existing.y;
                    if dx * dx + dy * dy < minimum_distance_squared {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn insert(&mut self, position: PortPosition, index: usize, cell_size: f64) {
        self.cells
            .entry(Self::cell_for(position, cell_size))
            .or_default()
            .push(index);
    }
}

#[derive(Clone, Copy)]
struct ClusterRegion {
    first_system: usize,
    system_count: usize,
    center: PortPosition,
    radius: f64,
}

fn generate_positions(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
) -> Result<Vec<PortPosition>, PortGenerationError> {
    let clusters = if parameters.shape == PortGalaxyShape::Cluster {
        make_cluster_regions(rng, parameters)
    } else {
        Vec::new()
    };

    let mut positions = Vec::with_capacity(parameters.system_count);
    let mut spatial_index = SpatialIndex::default();

    for system_index in 0..parameters.system_count {
        let mut accepted = None;
        for attempt in 0..MAX_ATTEMPTS_PER_SYSTEM {
            let candidate = sample_candidate(rng, parameters, system_index, attempt, &clusters);
            if candidate.x < 0.0
                || candidate.y < 0.0
                || candidate.x >= parameters.width
                || candidate.y >= parameters.height
            {
                continue;
            }
            if spatial_index.is_clear(
                candidate,
                &positions,
                parameters.minimum_system_spacing,
            ) {
                accepted = Some(candidate);
                break;
            }
        }

        let Some(position) = accepted else {
            return Err(PortGenerationError::PlacementFailed {
                placed: positions.len(),
                requested: parameters.system_count,
            });
        };
        spatial_index.insert(
            position,
            positions.len(),
            parameters.minimum_system_spacing,
        );
        positions.push(position);
    }

    Ok(positions)
}

fn sample_candidate(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    system_index: usize,
    _attempt: usize,
    clusters: &[ClusterRegion],
) -> PortPosition {
    match parameters.shape {
        PortGalaxyShape::Spiral => {
            let center = PortPosition {
                x: parameters.width * 0.5,
                y: parameters.height * 0.5,
            };
            let maximum_radius = parameters.width.min(parameters.height) * 0.5
                * parameters.edge_radius;
            let minimum_radius = maximum_radius * parameters.core_radius;
            let systems_per_arm = parameters.system_count.div_ceil(parameters.spiral_arms as usize);
            let arm = system_index % parameters.spiral_arms as usize;
            let ordinal = system_index / parameters.spiral_arms as usize;
            let progress = ((ordinal as f64 + random_unit(rng) * 0.9)
                / systems_per_arm as f64)
                .clamp(0.0, 1.0);
            let radius = minimum_radius
                + (maximum_radius - minimum_radius) * progress.powf(0.8);
            let base_angle = TAU * arm as f64 / parameters.spiral_arms as f64;
            let spiral_angle =
                base_angle + progress * parameters.spiral_tightness * TAU;
            let angle = spiral_angle + (random_unit(rng) - 0.5) * 0.2;
            let adjusted_radius =
                radius + (random_unit(rng) - 0.5) * maximum_radius * 0.05;
            PortPosition {
                x: center.x + adjusted_radius * angle.cos(),
                y: center.y + adjusted_radius * angle.sin(),
            }
        }
        PortGalaxyShape::Elliptical => {
            let angle = random_unit(rng) * TAU;
            let radial_fraction = random_unit(rng).sqrt();
            let radius_x = parameters.width * 0.5 * parameters.edge_radius;
            let radius_y = parameters.height * 0.5 * parameters.edge_radius * 0.6;
            PortPosition {
                x: parameters.width * 0.5 + radial_fraction * radius_x * angle.cos(),
                y: parameters.height * 0.5 + radial_fraction * radius_y * angle.sin(),
            }
        }
        PortGalaxyShape::Ring => {
            let angle = random_unit(rng) * TAU;
            let base_radius = parameters.width.min(parameters.height) * 0.5;
            let inner_radius = base_radius * 0.3;
            let outer_radius = base_radius * parameters.edge_radius;
            let radius = inner_radius + (outer_radius - inner_radius) * random_unit(rng);
            PortPosition {
                x: parameters.width * 0.5 + radius * angle.cos(),
                y: parameters.height * 0.5 + radius * angle.sin(),
            }
        }
        PortGalaxyShape::Cluster => {
            let region = clusters
                .iter()
                .find(|region| {
                    system_index >= region.first_system
                        && system_index < region.first_system + region.system_count
                })
                .expect("cluster regions cover every requested system");
            let angle = random_unit(rng) * TAU;
            let radius = region.radius * random_unit(rng).sqrt();
            PortPosition {
                x: region.center.x + radius * angle.cos(),
                y: region.center.y + radius * angle.sin(),
            }
        }
    }
}

fn make_cluster_regions(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
) -> Vec<ClusterRegion> {
    let cluster_count = 3 + random_range(rng, 4) as usize;
    let base_count = parameters.system_count / cluster_count;
    let remainder = parameters.system_count % cluster_count;
    let mut first_system = 0;
    let mut regions = Vec::with_capacity(cluster_count);
    let minimum_dimension = parameters.width.min(parameters.height);

    for cluster_index in 0..cluster_count {
        let system_count = base_count + if cluster_index < remainder { 1 } else { 0 };
        let packing_radius = parameters.minimum_system_spacing
            * (system_count as f64 / (std::f64::consts::PI * 0.48)).sqrt()
            * 1.25;
        let radius = (70.0 + random_unit(rng) * 80.0)
            .max(packing_radius)
            .min(minimum_dimension * 0.42);
        let margin_x = radius.min(parameters.width * 0.42);
        let margin_y = radius.min(parameters.height * 0.42);
        let center = PortPosition {
            x: margin_x + random_unit(rng) * (parameters.width - margin_x * 2.0),
            y: margin_y + random_unit(rng) * (parameters.height - margin_y * 2.0),
        };
        regions.push(ClusterRegion {
            first_system,
            system_count,
            center,
            radius,
        });
        first_system += system_count;
    }

    regions
}

fn generate_travel_lanes(
    rng: &mut DeterministicRng,
    systems: &[PortStarSystem],
    parameters: PortGenerationParameters,
) -> Vec<PortTravelLane> {
    if systems.len() < 2 {
        return Vec::new();
    }

    let mut connections: BTreeMap<(usize, usize), bool> = BTreeMap::new();
    let maximum_distance_squared = parameters.maximum_lane_distance.powi(2);

    // Port of GalaxyBuilder's local nearest-neighbour network, with undirected
    // edge canonicalization so reverse duplicates cannot be inserted.
    for (index, system) in systems.iter().enumerate() {
        let mut distances = Vec::new();
        for (other_index, other) in systems.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let dx = system.position.x - other.position.x;
            let dy = system.position.y - other.position.y;
            let distance_squared = dx * dx + dy * dy;
            if distance_squared <= maximum_distance_squared {
                distances.push((distance_squared, other_index));
            }
        }
        distances.sort_by(|left, right| left.0.total_cmp(&right.0));
        let connection_count = 2 + random_range(rng, 3) as usize;
        for (_, other_index) in distances.into_iter().take(connection_count) {
            let key = (index.min(other_index), index.max(other_index));
            connections.entry(key).or_insert(false);
        }
    }

    // Improvement over the reference: a Euclidean minimum-spanning backbone
    // guarantees that every generated system is reachable from every other one.
    let mut connected = vec![false; systems.len()];
    connected[0] = true;
    for _ in 1..systems.len() {
        let mut best: Option<(f64, usize, usize)> = None;
        for from in 0..systems.len() {
            if !connected[from] {
                continue;
            }
            for to in 0..systems.len() {
                if connected[to] {
                    continue;
                }
                let dx = systems[from].position.x - systems[to].position.x;
                let dy = systems[from].position.y - systems[to].position.y;
                let distance_squared = dx * dx + dy * dy;
                if best.is_none_or(|current| distance_squared < current.0) {
                    best = Some((distance_squared, from, to));
                }
            }
        }
        let Some((distance_squared, from, to)) = best else {
            break;
        };
        let key = (from.min(to), from.max(to));
        connections.insert(key, true);
        connected[to] = true;
    }

    connections
        .into_iter()
        .enumerate()
        .map(|(index, ((from, to), is_backbone))| {
            let dx = systems[from].position.x - systems[to].position.x;
            let dy = systems[from].position.y - systems[to].position.y;
            PortTravelLane {
                id: index as u32 + 1,
                from_system: systems[from].id,
                to_system: systems[to].id,
                distance: (dx * dx + dy * dy).sqrt(),
                is_backbone,
            }
        })
        .collect()
}

fn generate_star_type(rng: &mut DeterministicRng) -> PortStarType {
    match random_range(rng, 100) {
        0..50 => PortStarType::RedDwarf,
        50..75 => PortStarType::YellowStar,
        75..85 => PortStarType::BlueStar,
        85..92 => PortStarType::WhiteDwarf,
        92..97 => PortStarType::RedGiant,
        97..99 => PortStarType::NeutronStar,
        _ => PortStarType::BlackHole,
    }
}

fn generate_system_size(rng: &mut DeterministicRng) -> PortSystemSize {
    match random_range(rng, 100) {
        0..40 => PortSystemSize::Small,
        40..75 => PortSystemSize::Medium,
        75..95 => PortSystemSize::Large,
        _ => PortSystemSize::Huge,
    }
}

fn generate_planet_type(rng: &mut DeterministicRng) -> PortPlanetType {
    match random_range(rng, 100) {
        0..35 => PortPlanetType::Rocky,
        35..50 => PortPlanetType::Desert,
        50..65 => PortPlanetType::Ocean,
        65..75 => PortPlanetType::Frozen,
        75..85 => PortPlanetType::GasGiant,
        85..92 => PortPlanetType::IceGiant,
        92..97 => PortPlanetType::Volcanic,
        _ => PortPlanetType::Toxic,
    }
}

fn generate_planets(
    rng: &mut DeterministicRng,
    system_name: &str,
    system_size: PortSystemSize,
) -> Vec<PortPlanet> {
    let (base_count, variation) = match system_size {
        PortSystemSize::Small => (1, 2),
        PortSystemSize::Medium => (3, 3),
        PortSystemSize::Large => (5, 4),
        PortSystemSize::Huge => (7, 5),
    };
    let planet_count = base_count + random_range(rng, variation + 1) as usize;
    let roman_numerals = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    let mut planets = Vec::with_capacity(planet_count);

    for index in 0..planet_count {
        let planet_type = generate_planet_type(rng);
        let mut size = 0.3 + random_unit(rng) * 2.0;
        let mut mass = size * size * (0.8 + random_unit(rng) * 0.4);
        let orbital_radius = 0.3 + index as f64 * 0.7 + random_unit(rng) * 0.5;

        match planet_type {
            PortPlanetType::GasGiant => {
                size *= 3.0 + random_unit(rng) * 2.0;
                mass *= 10.0 + random_unit(rng) * 50.0;
            }
            PortPlanetType::IceGiant => {
                size *= 2.0 + random_unit(rng) * 1.5;
                mass *= 5.0 + random_unit(rng) * 10.0;
            }
            _ => {}
        }

        let moons = if size > 1.5 {
            (size * (1.0 + random_unit(rng))) as u32
        } else if size > 0.8 {
            random_range(rng, 3) as u32
        } else {
            0
        };

        let base_temperature = 300.0 / orbital_radius.sqrt();
        let temperature_variation = 20.0 + random_unit(rng) * 40.0;
        let mut maximum_temperature = base_temperature + temperature_variation;
        let mut minimum_temperature = base_temperature - temperature_variation;
        match planet_type {
            PortPlanetType::Volcanic => {
                maximum_temperature += 100.0;
                minimum_temperature += 50.0;
            }
            PortPlanetType::Frozen => {
                maximum_temperature = maximum_temperature.min(200.0);
                minimum_temperature = minimum_temperature.min(150.0);
            }
            PortPlanetType::Desert => {
                maximum_temperature += 50.0;
                minimum_temperature -= 30.0;
            }
            PortPlanetType::Ocean => {
                maximum_temperature = base_temperature + temperature_variation * 0.5;
                minimum_temperature = base_temperature - temperature_variation * 0.5;
            }
            _ => {}
        }

        let numeral = roman_numerals.get(index).copied().unwrap_or("X");
        let suffix = if index < roman_numerals.len() {
            numeral.to_owned()
        } else {
            (index + 1).to_string()
        };
        planets.push(PortPlanet {
            name: format!("{system_name} {suffix}"),
            planet_type,
            size_earth_radii: size,
            mass_earth_masses: mass,
            moons,
            orbital_radius_au: orbital_radius,
            minimum_temperature_kelvin: minimum_temperature,
            maximum_temperature_kelvin: maximum_temperature,
        });
    }

    planets
}

fn random_range(rng: &mut DeterministicRng, upper_exclusive: u64) -> u64 {
    rng.range(upper_exclusive)
        .expect("generator random ranges are always non-empty")
}

fn random_unit(rng: &mut DeterministicRng) -> f64 {
    random_range(rng, 1_000_001) as f64 / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn parameters(shape: PortGalaxyShape, system_count: usize) -> PortGenerationParameters {
        PortGenerationParameters {
            shape,
            system_count,
            seed: 42,
            ..PortGenerationParameters::default()
        }
    }

    fn assert_spacing(galaxy: &PortGalaxy) {
        let minimum_squared = galaxy.parameters.minimum_system_spacing.powi(2);
        for first in 0..galaxy.systems.len() {
            for second in first + 1..galaxy.systems.len() {
                let left = galaxy.systems[first].position;
                let right = galaxy.systems[second].position;
                let dx = left.x - right.x;
                let dy = left.y - right.y;
                assert!(
                    dx * dx + dy * dy >= minimum_squared,
                    "systems {} and {} overlap",
                    galaxy.systems[first].id,
                    galaxy.systems[second].id
                );
            }
        }
    }

    #[test]
    fn same_seed_produces_identical_galaxies() {
        let parameters = parameters(PortGalaxyShape::Spiral, 180);
        let first = GalaxyBuilderPortGenerator::generate(parameters).unwrap();
        let second = GalaxyBuilderPortGenerator::generate(parameters).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn all_four_shapes_generate_exact_counts_without_overlap() {
        for shape in PortGalaxyShape::ALL {
            let galaxy = GalaxyBuilderPortGenerator::generate(parameters(shape, 160))
                .unwrap_or_else(|error| panic!("{} generation failed: {error}", shape.label()));
            assert_eq!(galaxy.systems.len(), 160);
            assert!(galaxy.systems.iter().all(|system| {
                system.position.x >= 0.0
                    && system.position.x < galaxy.parameters.width
                    && system.position.y >= 0.0
                    && system.position.y < galaxy.parameters.height
            }));
            assert_spacing(&galaxy);
        }
    }

    #[test]
    fn generator_supports_fifteen_hundred_systems() {
        let mut parameters = parameters(PortGalaxyShape::Elliptical, 1_500);
        parameters.width = 5_000.0;
        parameters.height = 5_000.0;
        let galaxy = GalaxyBuilderPortGenerator::generate(parameters).unwrap();
        assert_eq!(galaxy.systems.len(), 1_500);
    }

    #[test]
    fn travel_lanes_are_unique_and_connect_the_whole_galaxy() {
        let galaxy =
            GalaxyBuilderPortGenerator::generate(parameters(PortGalaxyShape::Spiral, 120))
                .unwrap();
        let mut edges = BTreeSet::new();
        let mut adjacency = vec![Vec::new(); galaxy.systems.len()];

        for lane in &galaxy.travel_lanes {
            assert_ne!(lane.from_system, lane.to_system);
            let edge = (
                lane.from_system.min(lane.to_system),
                lane.from_system.max(lane.to_system),
            );
            assert!(edges.insert(edge), "duplicate travel lane {edge:?}");
            let from = lane.from_system as usize - 1;
            let to = lane.to_system as usize - 1;
            adjacency[from].push(to);
            adjacency[to].push(from);
        }

        let mut visited = vec![false; galaxy.systems.len()];
        let mut stack = vec![0];
        visited[0] = true;
        while let Some(node) = stack.pop() {
            for neighbor in &adjacency[node] {
                if !visited[*neighbor] {
                    visited[*neighbor] = true;
                    stack.push(*neighbor);
                }
            }
        }
        assert!(visited.iter().all(|value| *value));
    }

    #[test]
    fn planets_have_valid_ranges_and_system_names() {
        let galaxy =
            GalaxyBuilderPortGenerator::generate(parameters(PortGalaxyShape::Cluster, 80))
                .unwrap();
        for system in &galaxy.systems {
            assert!((1..=12).contains(&system.planets.len()));
            for (index, planet) in system.planets.iter().enumerate() {
                assert!(planet.name.starts_with(&system.name));
                assert!(planet.size_earth_radii > 0.0);
                assert!(planet.mass_earth_masses > 0.0);
                assert!(planet.orbital_radius_au > 0.0);
                assert!(planet.minimum_temperature_kelvin <= planet.maximum_temperature_kelvin);
                if index > 0 {
                    assert!(
                        system.planets[index - 1].orbital_radius_au < planet.orbital_radius_au
                    );
                }
            }
        }
    }

    #[test]
    fn invalid_system_counts_are_rejected() {
        let mut parameters = parameters(PortGalaxyShape::Elliptical, 1);
        assert!(matches!(
            GalaxyBuilderPortGenerator::generate(parameters),
            Err(PortGenerationError::InvalidSystemCount(1))
        ));
        parameters.system_count = PORT_MAX_SYSTEM_COUNT + 1;
        assert!(matches!(
            GalaxyBuilderPortGenerator::generate(parameters),
            Err(PortGenerationError::InvalidSystemCount(_))
        ));
    }
}
