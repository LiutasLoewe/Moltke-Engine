//! Experimental Rust translation of GalaxyBuilder's C++ galaxy generator.
//! Source: https://github.com/guilhermehenschel/GalaxyBuilder
//! Copyright (c) 2025 Galaxy Builder Team. See GALAXY_BUILDER_LICENSE.txt.
//!
//! This module intentionally does not reuse Stellar Reach's production galaxy
//! generator. Its algorithms and documented generation limits are kept separate
//! so the C++ implementation can be compared before any later improvements.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use moltke_core::DeterministicRng;

const TAU: f64 = std::f64::consts::TAU;
const MIN_SYSTEM_DISTANCE: f64 = 50.0;
const MAX_TRAVEL_LANE_DISTANCE: f64 = 150.0;
const DEFAULT_GALAXY_WIDTH: f64 = 1_000.0;
const DEFAULT_GALAXY_HEIGHT: f64 = 1_000.0;
const MAX_ATTEMPT_MULTIPLIER: usize = 100;
const MIN_PLACEMENT_DISTANCE: f64 = 8.0;
const SPACING_RELAXATION_FACTOR: f64 = 0.85;
const MAX_SPACING_RELAXATION_PASSES: usize = 12;

pub const MIN_SYSTEM_COUNT: usize = 10;
pub const MAX_SYSTEM_COUNT: usize = 1_000;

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
    /// Zero requests a new seed, as in the original C++ generator.
    pub seed: u64,
}

impl Default for PortGenerationParameters {
    fn default() -> Self {
        Self {
            system_count: 50,
            shape: PortGalaxyShape::Spiral,
            width: DEFAULT_GALAXY_WIDTH,
            height: DEFAULT_GALAXY_HEIGHT,
            spiral_arms: 2,
            spiral_tightness: 0.5,
            core_radius: 0.2,
            edge_radius: 0.8,
            seed: 0,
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
    GasGiant,
    IceGiant,
    Desert,
    Ocean,
    Frozen,
    Volcanic,
    Toxic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortPlanet {
    pub name: String,
    pub planet_type: PortPlanetType,
    pub size: f64,
    pub mass: f64,
    pub number_of_moons: u32,
    pub orbital_radius: f64,
    pub maximum_temperature: f64,
    pub minimum_temperature: f64,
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
    /// True when this lane belongs to the connectivity backbone added by the Rust test port.
    pub is_backbone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortGalaxy {
    pub seed: u64,
    pub width: f64,
    pub height: f64,
    pub parameters: PortGenerationParameters,
    /// Actual hard minimum center-to-center distance after density adaptation.
    pub effective_min_system_distance: f64,
    pub systems: Vec<PortStarSystem>,
    pub travel_lanes: Vec<PortTravelLane>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PortGenerationError {
    InvalidSystemCount(usize),
    InvalidParameter(&'static str),
    InsufficientPlacement {
        requested: usize,
        generated: usize,
        minimum_distance: f64,
    },
}

impl fmt::Display for PortGenerationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSystemCount(count) => write!(
                formatter,
                "system count {count} is outside {MIN_SYSTEM_COUNT}..={MAX_SYSTEM_COUNT}"
            ),
            Self::InvalidParameter(name) => {
                write!(formatter, "invalid generation parameter: {name}")
            }
            Self::InsufficientPlacement {
                requested,
                generated,
                minimum_distance,
            } => write!(
                formatter,
                "could place only {generated} of {requested} systems with a minimum spacing of {minimum_distance:.2}"
            ),
        }
    }
}

impl std::error::Error for PortGenerationError {}

/// Standalone translation of GalaxyBuilder's C++ GalaxyGenerator.
pub struct GalaxyBuilderPortGenerator;

impl GalaxyBuilderPortGenerator {
    pub fn generate(
        mut parameters: PortGenerationParameters,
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
        parameters.seed = seed;

        let mut rng = DeterministicRng::seeded(seed);
        let (positions, effective_min_system_distance) =
            generate_system_positions(&mut rng, parameters)?;
        let mut systems = Vec::with_capacity(positions.len());

        for (index, position) in positions.into_iter().enumerate() {
            let id = u32::try_from(index + 1)
                .map_err(|_| PortGenerationError::InvalidParameter("system_count"))?;
            let name = format!("System_{id}");
            let star_type = generate_random_star_type(&mut rng);
            let system_size = generate_random_system_size(&mut rng);
            let planets = generate_planets(&mut rng, &name, system_size);

            systems.push(PortStarSystem {
                id,
                name,
                position,
                star_type,
                size: system_size,
                planets,
            });
        }

        let travel_lanes = connect_nearest_systems(&mut rng, &systems);

        Ok(PortGalaxy {
            seed,
            width: parameters.width,
            height: parameters.height,
            parameters,
            effective_min_system_distance,
            systems,
            travel_lanes,
        })
    }
}

fn validate_parameters(parameters: PortGenerationParameters) -> Result<(), PortGenerationError> {
    if !(MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT).contains(&parameters.system_count) {
        return Err(PortGenerationError::InvalidSystemCount(
            parameters.system_count,
        ));
    }
    if !parameters.width.is_finite()
        || !parameters.height.is_finite()
        || parameters.width <= 0.0
        || parameters.height <= 0.0
    {
        return Err(PortGenerationError::InvalidParameter("width/height"));
    }
    if parameters.spiral_arms == 0 {
        return Err(PortGenerationError::InvalidParameter("spiral_arms"));
    }
    if !parameters.spiral_tightness.is_finite()
        || !parameters.core_radius.is_finite()
        || !parameters.edge_radius.is_finite()
    {
        return Err(PortGenerationError::InvalidParameter(
            "spiral/core/edge parameters",
        ));
    }
    Ok(())
}

fn generate_system_positions(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
) -> Result<(Vec<PortPosition>, f64), PortGenerationError> {
    let map_area = parameters.width * parameters.height;
    let per_system_area = map_area / parameters.system_count as f64;
    let mut minimum_distance =
        (per_system_area.sqrt() * 0.9).clamp(MIN_PLACEMENT_DISTANCE, MIN_SYSTEM_DISTANCE);
    let mut last_generated = 0;

    for pass in 0..=MAX_SPACING_RELAXATION_PASSES {
        let mut attempt_rng = rng.clone();
        let positions =
            generate_system_positions_at_spacing(&mut attempt_rng, parameters, minimum_distance);

        if positions.len() == parameters.system_count {
            *rng = attempt_rng;
            return Ok((positions, minimum_distance));
        }

        last_generated = positions.len();
        if pass == MAX_SPACING_RELAXATION_PASSES || minimum_distance <= MIN_PLACEMENT_DISTANCE {
            break;
        }

        minimum_distance =
            (minimum_distance * SPACING_RELAXATION_FACTOR).max(MIN_PLACEMENT_DISTANCE);
    }

    Err(PortGenerationError::InsufficientPlacement {
        requested: parameters.system_count,
        generated: last_generated,
        minimum_distance,
    })
}

fn generate_system_positions_at_spacing(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    minimum_distance: f64,
) -> Vec<PortPosition> {
    match parameters.shape {
        PortGalaxyShape::Spiral => generate_spiral_galaxy(rng, parameters, minimum_distance),
        PortGalaxyShape::Elliptical => {
            generate_elliptical_galaxy(rng, parameters, minimum_distance)
        }
        PortGalaxyShape::Ring => generate_ring_galaxy(rng, parameters, minimum_distance),
        PortGalaxyShape::Cluster => generate_cluster_galaxy(rng, parameters, minimum_distance),
    }
}

fn generate_spiral_galaxy(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    minimum_distance: f64,
) -> Vec<PortPosition> {
    let center_x = parameters.width / 2.0;
    let center_y = parameters.height / 2.0;
    let maximum_radius = parameters.width.min(parameters.height) / 2.0 * parameters.edge_radius;
    let minimum_radius = maximum_radius * parameters.core_radius;

    let mut positions = Vec::with_capacity(parameters.system_count);
    let spiral_arm_count = parameters.spiral_arms as usize;
    let systems_per_arm = parameters.system_count / spiral_arm_count;
    let remaining_systems = parameters.system_count % spiral_arm_count;

    for arm in 0..spiral_arm_count {
        let systems_in_this_arm = systems_per_arm + if arm < remaining_systems { 1 } else { 0 };
        let arm_density_scale = (systems_in_this_arm as f64 / 150.0).sqrt().max(1.0);
        let mut systems_generated_in_arm = 0_usize;
        let mut attempts = 0_usize;
        let max_attempts = systems_in_this_arm * MAX_ATTEMPT_MULTIPLIER;

        while systems_generated_in_arm < systems_in_this_arm && attempts < max_attempts {
            // Randomize the order along each arm. Sequential placement can block
            // later fixed progress slots before the full arm has been populated.
            let arm_progress = if systems_in_this_arm == 1 {
                0.5
            } else {
                random_unit(rng)
            };
            let radius =
                minimum_radius + (maximum_radius - minimum_radius) * arm_progress.powf(0.8);
            let base_angle = TAU * arm as f64 / spiral_arm_count as f64;
            let spiral_angle = base_angle + arm_progress * parameters.spiral_tightness * TAU;
            let random_angle_offset = (random_unit(rng) - 0.5) * 0.2 * arm_density_scale;
            let random_radius_offset =
                (random_unit(rng) - 0.5) * (maximum_radius * 0.05 * arm_density_scale);
            let final_angle = spiral_angle + random_angle_offset;
            let final_radius = radius + random_radius_offset;
            let position = PortPosition {
                x: center_x + final_radius * final_angle.cos(),
                y: center_y + final_radius * final_angle.sin(),
            };

            if is_in_bounds(position, parameters)
                && is_valid_system_position(&positions, position, minimum_distance)
            {
                positions.push(position);
                systems_generated_in_arm += 1;
            }

            attempts += 1;
        }

        if systems_generated_in_arm < systems_in_this_arm {
            break;
        }
    }

    positions
}

fn generate_elliptical_galaxy(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    minimum_distance: f64,
) -> Vec<PortPosition> {
    let center_x = parameters.width / 2.0;
    let center_y = parameters.height / 2.0;
    let maximum_radius_x = parameters.width / 2.0 * parameters.edge_radius;
    let maximum_radius_y = parameters.height / 2.0 * parameters.edge_radius * 0.6;

    let mut positions = Vec::with_capacity(parameters.system_count);
    let mut attempts = 0_usize;
    let max_attempts = parameters.system_count * MAX_ATTEMPT_MULTIPLIER;

    while positions.len() < parameters.system_count && attempts < max_attempts {
        let angle = random_unit(rng) * TAU;
        let radius_fraction = random_unit(rng).sqrt();
        let position = PortPosition {
            x: center_x + radius_fraction * maximum_radius_x * angle.cos(),
            y: center_y + radius_fraction * maximum_radius_y * angle.sin(),
        };

        if is_in_bounds(position, parameters)
            && is_valid_system_position(&positions, position, minimum_distance)
        {
            positions.push(position);
        }
        attempts += 1;
    }

    positions
}

fn generate_ring_galaxy(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    minimum_distance: f64,
) -> Vec<PortPosition> {
    let center_x = parameters.width / 2.0;
    let center_y = parameters.height / 2.0;
    let minimum_dimension = parameters.width.min(parameters.height);
    let inner_radius = minimum_dimension / 2.0 * 0.3;
    let outer_radius = minimum_dimension / 2.0 * parameters.edge_radius;

    let mut positions = Vec::with_capacity(parameters.system_count);
    let mut attempts = 0_usize;
    let max_attempts = parameters.system_count * MAX_ATTEMPT_MULTIPLIER;

    while positions.len() < parameters.system_count && attempts < max_attempts {
        let angle = random_unit(rng) * TAU;
        let radius = inner_radius + (outer_radius - inner_radius) * random_unit(rng);
        let position = PortPosition {
            x: center_x + radius * angle.cos(),
            y: center_y + radius * angle.sin(),
        };

        if is_in_bounds(position, parameters)
            && is_valid_system_position(&positions, position, minimum_distance)
        {
            positions.push(position);
        }
        attempts += 1;
    }

    positions
}

fn generate_cluster_galaxy(
    rng: &mut DeterministicRng,
    parameters: PortGenerationParameters,
    minimum_distance: f64,
) -> Vec<PortPosition> {
    let number_of_clusters = 3 + (random_int_0_100(rng) % 4) as usize;
    let systems_per_cluster = parameters.system_count.div_ceil(number_of_clusters);
    let mut positions = Vec::with_capacity(parameters.system_count);
    let mut total_systems_generated = 0_usize;

    for _cluster in 0..number_of_clusters {
        if total_systems_generated >= parameters.system_count {
            break;
        }
        let systems_in_this_cluster =
            systems_per_cluster.min(parameters.system_count - total_systems_generated);
        let base_cluster_radius = 50.0 + random_unit(rng) * 100.0;
        let density_scale = (systems_in_this_cluster as f64 / 100.0).sqrt().max(1.0);
        let cluster_radius = (base_cluster_radius * density_scale)
            .min(parameters.width.min(parameters.height) * 0.35);
        let cluster_x =
            cluster_radius + random_unit(rng) * (parameters.width - cluster_radius * 2.0);
        let cluster_y =
            cluster_radius + random_unit(rng) * (parameters.height - cluster_radius * 2.0);
        let mut systems_generated = 0_usize;
        let max_attempts = systems_in_this_cluster * MAX_ATTEMPT_MULTIPLIER;
        let mut attempts = 0_usize;

        while systems_generated < systems_in_this_cluster && attempts < max_attempts {
            let angle = random_unit(rng) * TAU;
            // Keep the original C++ distribution: radius is uniform, not sqrt-uniform.
            let radius = random_unit(rng) * cluster_radius;
            let position = PortPosition {
                x: cluster_x + radius * angle.cos(),
                y: cluster_y + radius * angle.sin(),
            };

            if is_in_bounds(position, parameters)
                && is_valid_system_position(&positions, position, minimum_distance)
            {
                positions.push(position);
                systems_generated += 1;
                total_systems_generated += 1;
            }
            attempts += 1;
        }
    }

    positions
}

fn is_in_bounds(position: PortPosition, parameters: PortGenerationParameters) -> bool {
    position.x >= 0.0
        && position.x < parameters.width
        && position.y >= 0.0
        && position.y < parameters.height
}

fn is_valid_system_position(
    positions: &[PortPosition],
    candidate: PortPosition,
    minimum_distance: f64,
) -> bool {
    let minimum_distance_squared = minimum_distance * minimum_distance;
    positions.iter().all(|existing| {
        let dx = existing.x - candidate.x;
        let dy = existing.y - candidate.y;
        dx * dx + dy * dy >= minimum_distance_squared
    })
}

fn connect_nearest_systems(
    rng: &mut DeterministicRng,
    systems: &[PortStarSystem],
) -> Vec<PortTravelLane> {
    let mut lanes = Vec::new();
    let mut next_lane_id = 1_u32;

    for (index, system) in systems.iter().enumerate() {
        let mut distances = Vec::new();

        for (other_index, other) in systems.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let dx = system.position.x - other.position.x;
            let dy = system.position.y - other.position.y;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance <= MAX_TRAVEL_LANE_DISTANCE {
                distances.push((distance, other_index));
            }
        }

        distances.sort_by(|left, right| {
            left.0
                .total_cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
        });
        let connections_to_make = distances
            .len()
            .min(2 + (random_int_0_100(rng) % 3) as usize);

        // Deliberately preserve the original behavior: the other endpoint may
        // independently add the reverse lane with a different lane ID.
        for (distance, other_index) in distances.into_iter().take(connections_to_make) {
            lanes.push(PortTravelLane {
                id: next_lane_id,
                from_system: system.id,
                to_system: systems[other_index].id,
                distance,
                is_backbone: false,
            });
            next_lane_id += 1;
        }
    }

    add_connectivity_backbone(systems, &mut lanes, &mut next_lane_id);
    lanes
}

/// Adds a deterministic minimum-spanning-tree backbone after the original local links.
/// Backbone links are bidirectional; local GalaxyBuilder links remain untouched unless
/// they are already part of the spanning tree, in which case they are marked as backbone.
fn add_connectivity_backbone(
    systems: &[PortStarSystem],
    lanes: &mut Vec<PortTravelLane>,
    next_lane_id: &mut u32,
) {
    let count = systems.len();
    if count < 2 {
        return;
    }

    let mut in_tree = vec![false; count];
    let mut best_distance = vec![f64::INFINITY; count];
    let mut parent = vec![usize::MAX; count];

    in_tree[0] = true;
    for index in 1..count {
        best_distance[index] = system_distance(&systems[0], &systems[index]);
        parent[index] = 0;
    }

    for _ in 1..count {
        let next = (0..count)
            .filter(|&index| !in_tree[index])
            .min_by(|&left, &right| {
                best_distance[left]
                    .total_cmp(&best_distance[right])
                    .then_with(|| left.cmp(&right))
            })
            .expect("an unvisited system remains until the spanning tree is complete");

        in_tree[next] = true;
        let parent_index = parent[next];
        let from_id = systems[parent_index].id;
        let to_id = systems[next].id;
        let distance = best_distance[next];

        mark_or_add_backbone_direction(lanes, next_lane_id, from_id, to_id, distance);
        mark_or_add_backbone_direction(lanes, next_lane_id, to_id, from_id, distance);

        for candidate in 0..count {
            if in_tree[candidate] {
                continue;
            }

            let distance = system_distance(&systems[next], &systems[candidate]);
            if distance < best_distance[candidate] {
                best_distance[candidate] = distance;
                parent[candidate] = next;
            }
        }
    }
}

fn mark_or_add_backbone_direction(
    lanes: &mut Vec<PortTravelLane>,
    next_lane_id: &mut u32,
    from_system: u32,
    to_system: u32,
    distance: f64,
) {
    if let Some(existing) = lanes
        .iter_mut()
        .find(|lane| lane.from_system == from_system && lane.to_system == to_system)
    {
        existing.is_backbone = true;
        return;
    }

    lanes.push(PortTravelLane {
        id: *next_lane_id,
        from_system,
        to_system,
        distance,
        is_backbone: true,
    });
    *next_lane_id += 1;
}

fn system_distance(first: &PortStarSystem, second: &PortStarSystem) -> f64 {
    let dx = first.position.x - second.position.x;
    let dy = first.position.y - second.position.y;
    (dx * dx + dy * dy).sqrt()
}

fn generate_random_star_type(rng: &mut DeterministicRng) -> PortStarType {
    star_type_for_percentile(random_percent_0_99(rng))
}

fn star_type_for_percentile(percentile: u32) -> PortStarType {
    match percentile {
        0..50 => PortStarType::RedDwarf,
        50..75 => PortStarType::YellowStar,
        75..85 => PortStarType::BlueStar,
        85..92 => PortStarType::WhiteDwarf,
        92..97 => PortStarType::RedGiant,
        97..99 => PortStarType::NeutronStar,
        _ => PortStarType::BlackHole,
    }
}

fn generate_random_system_size(rng: &mut DeterministicRng) -> PortSystemSize {
    system_size_for_percentile(random_percent_0_99(rng))
}

fn system_size_for_percentile(percentile: u32) -> PortSystemSize {
    match percentile {
        0..40 => PortSystemSize::Small,
        40..75 => PortSystemSize::Medium,
        75..95 => PortSystemSize::Large,
        _ => PortSystemSize::Huge,
    }
}

fn generate_random_planet_type(rng: &mut DeterministicRng) -> PortPlanetType {
    planet_type_for_percentile(random_percent_0_99(rng))
}

fn planet_type_for_percentile(percentile: u32) -> PortPlanetType {
    match percentile {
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
    let (base_planet_count, max_variation) = match system_size {
        PortSystemSize::Small => (1_usize, 2_usize),
        PortSystemSize::Medium => (3, 3),
        PortSystemSize::Large => (5, 4),
        PortSystemSize::Huge => (7, 5),
    };
    let planet_count = base_planet_count + (random_int_0_100(rng) as usize % (max_variation + 1));
    let roman_numerals = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    let mut planets = Vec::with_capacity(planet_count);

    for index in 0..planet_count {
        let planet_type = generate_random_planet_type(rng);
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
            random_int_0_100(rng) % 3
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
                let ocean_variation = temperature_variation * 0.5;
                maximum_temperature = base_temperature + ocean_variation;
                minimum_temperature = base_temperature - ocean_variation;
            }
            _ => {}
        }

        let planet_suffix = roman_numerals
            .get(index)
            .map_or_else(|| (index + 1).to_string(), |numeral| numeral.to_string());

        planets.push(PortPlanet {
            name: format!("{system_name} {planet_suffix}"),
            planet_type,
            size,
            mass,
            number_of_moons: moons,
            orbital_radius,
            maximum_temperature,
            minimum_temperature,
        });
    }

    planets
}

fn random_int_0_100(rng: &mut DeterministicRng) -> u32 {
    random_range(rng, 101) as u32
}

fn random_percent_0_99(rng: &mut DeterministicRng) -> u32 {
    random_range(rng, 100) as u32
}

fn random_range(rng: &mut DeterministicRng, upper_exclusive: u64) -> u64 {
    rng.range(upper_exclusive)
        .expect("GalaxyBuilder translation uses only non-empty random ranges")
}

fn random_unit(rng: &mut DeterministicRng) -> f64 {
    // Use the full 53-bit f64 mantissa in the same [0, 1) interval as
    // std::uniform_real_distribution. The engine is still SplitMix64;
    // see GALAXY_BUILDER_PORT_AUDIT.md for that compatibility gap.
    (rng.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn parameters(shape: PortGalaxyShape, system_count: usize) -> PortGenerationParameters {
        PortGenerationParameters {
            system_count,
            shape,
            seed: 42,
            ..PortGenerationParameters::default()
        }
    }

    #[test]
    fn documented_generator_limits_are_ten_to_one_thousand() {
        for count in [10, 50, 200, 400, 600, 800, 1_000] {
            let mut params = parameters(PortGalaxyShape::Elliptical, count);
            params.width = 2_000.0;
            params.height = 2_000.0;
            let galaxy = GalaxyBuilderPortGenerator::generate(params).unwrap();
            assert_eq!(galaxy.systems.len(), count);
            assert!(
                (MIN_PLACEMENT_DISTANCE..=MIN_SYSTEM_DISTANCE)
                    .contains(&galaxy.effective_min_system_distance)
            );
        }

        for count in [0, 9, 1_001] {
            let params = parameters(PortGalaxyShape::Elliptical, count);
            assert!(matches!(
                GalaxyBuilderPortGenerator::generate(params),
                Err(PortGenerationError::InvalidSystemCount(_))
            ));
        }
    }

    #[test]
    fn stellaris_presets_generate_exact_counts_for_every_original_shape() {
        for count in [200, 400, 600, 800, 1_000] {
            for (shape_index, shape) in PortGalaxyShape::ALL.into_iter().enumerate() {
                let params = PortGenerationParameters {
                    system_count: count,
                    shape,
                    width: 1_000.0,
                    height: 1_000.0,
                    seed: 42 + count as u64 + shape_index as u64,
                    ..PortGenerationParameters::default()
                };
                let galaxy = GalaxyBuilderPortGenerator::generate(params).unwrap_or_else(|error| {
                    panic!(
                        "{} with {count} systems failed to generate: {error}",
                        shape.label()
                    )
                });

                assert_eq!(
                    galaxy.systems.len(),
                    count,
                    "{} returned fewer systems than requested",
                    shape.label()
                );
                assert!(
                    (MIN_PLACEMENT_DISTANCE..=MIN_SYSTEM_DISTANCE)
                        .contains(&galaxy.effective_min_system_distance)
                );

                let minimum_distance_squared = galaxy.effective_min_system_distance.powi(2);
                for first in 0..galaxy.systems.len() {
                    for second in (first + 1)..galaxy.systems.len() {
                        let a = galaxy.systems[first].position;
                        let b = galaxy.systems[second].position;
                        let dx = a.x - b.x;
                        let dy = a.y - b.y;
                        assert!(
                            dx * dx + dy * dy + 1e-8 >= minimum_distance_squared,
                            "{} placed overlapping systems at {} systems",
                            shape.label(),
                            count
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn source_generation_defaults_match_galaxy_builder() {
        let params = PortGenerationParameters::default();
        assert_eq!(params.system_count, 50);
        assert_eq!(params.width, 1_000.0);
        assert_eq!(params.height, 1_000.0);
        assert_eq!(params.shape, PortGalaxyShape::Spiral);
        assert_eq!(params.spiral_arms, 2);
        assert_eq!(params.spiral_tightness, 0.5);
        assert_eq!(params.core_radius, 0.2);
        assert_eq!(params.edge_radius, 0.8);
    }

    #[test]
    fn same_nonzero_seed_produces_identical_galaxies() {
        let params = parameters(PortGalaxyShape::Spiral, 80);
        let first = GalaxyBuilderPortGenerator::generate(params).unwrap();
        let second = GalaxyBuilderPortGenerator::generate(params).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn all_four_original_shapes_can_be_generated() {
        for shape in PortGalaxyShape::ALL {
            let mut params = parameters(shape, 60);
            params.width = 1_600.0;
            params.height = 1_600.0;
            let galaxy = GalaxyBuilderPortGenerator::generate(params)
                .unwrap_or_else(|error| panic!("{} generation failed: {error}", shape.label()));
            assert!(!galaxy.systems.is_empty());
            assert!(galaxy.systems.iter().all(|system| {
                system.position.x >= 0.0
                    && system.position.x < galaxy.width
                    && system.position.y >= 0.0
                    && system.position.y < galaxy.height
            }));
        }
    }

    #[test]
    fn original_spiral_controls_change_the_distribution() {
        let mut two_arms = parameters(PortGalaxyShape::Spiral, 100);
        two_arms.spiral_arms = 2;
        two_arms.spiral_tightness = 0.5;
        let galaxy_two_arms = GalaxyBuilderPortGenerator::generate(two_arms).unwrap();

        let mut four_arms = two_arms;
        four_arms.spiral_arms = 4;
        let galaxy_four_arms = GalaxyBuilderPortGenerator::generate(four_arms).unwrap();

        let positions_differ = galaxy_two_arms
            .systems
            .iter()
            .zip(&galaxy_four_arms.systems)
            .any(|(left, right)| {
                (left.position.x - right.position.x).abs() > 10.0
                    || (left.position.y - right.position.y).abs() > 10.0
            });
        assert!(positions_differ, "arm count must affect the spiral layout");

        let mut loose = two_arms;
        loose.spiral_tightness = 0.2;
        let loose_galaxy = GalaxyBuilderPortGenerator::generate(loose).unwrap();
        let mut tight = two_arms;
        tight.spiral_tightness = 1.0;
        let tight_galaxy = GalaxyBuilderPortGenerator::generate(tight).unwrap();

        let tightness_changes_positions = loose_galaxy
            .systems
            .iter()
            .zip(&tight_galaxy.systems)
            .any(|(left, right)| {
                (left.position.x - right.position.x).abs() > 10.0
                    || (left.position.y - right.position.y).abs() > 10.0
            });
        assert!(
            tightness_changes_positions,
            "spiral tightness must affect the spiral layout"
        );
    }

    #[test]
    fn core_and_edge_radii_change_the_spread() {
        let mut large_core = parameters(PortGalaxyShape::Spiral, 60);
        large_core.core_radius = 0.5;
        large_core.edge_radius = 0.8;
        let galaxy_large_core = GalaxyBuilderPortGenerator::generate(large_core).unwrap();

        let mut small_core = large_core;
        small_core.core_radius = 0.1;
        small_core.edge_radius = 0.9;
        let galaxy_small_core = GalaxyBuilderPortGenerator::generate(small_core).unwrap();

        let average_radius = |galaxy: &PortGalaxy| {
            let center_x = galaxy.width / 2.0;
            let center_y = galaxy.height / 2.0;
            galaxy
                .systems
                .iter()
                .map(|system| {
                    let dx = system.position.x - center_x;
                    let dy = system.position.y - center_y;
                    (dx * dx + dy * dy).sqrt()
                })
                .sum::<f64>()
                / galaxy.systems.len() as f64
        };

        assert!(
            average_radius(&galaxy_large_core) > average_radius(&galaxy_small_core),
            "a larger core radius should move the arm's inner placement radius outward"
        );
    }

    #[test]
    fn all_original_shapes_meet_the_authors_eighty_percent_count_tolerance() {
        for shape in PortGalaxyShape::ALL {
            let params = PortGenerationParameters {
                system_count: 50,
                shape,
                seed: 12_345,
                ..PortGenerationParameters::default()
            };
            let galaxy = GalaxyBuilderPortGenerator::generate(params).unwrap();
            assert!(
                galaxy.systems.len() >= 40,
                "{} generated {} of 50 systems; original tests allow a maximum 20% shortfall",
                shape.label(),
                galaxy.systems.len()
            );
            assert!(galaxy.systems.iter().all(|system| {
                system.position.x >= 0.0
                    && system.position.x < galaxy.width
                    && system.position.y >= 0.0
                    && system.position.y < galaxy.height
            }));
        }
    }

    #[test]
    fn spiral_arm_count_must_be_positive() {
        let mut params = parameters(PortGalaxyShape::Spiral, 50);
        params.spiral_arms = 0;
        assert!(matches!(
            GalaxyBuilderPortGenerator::generate(params),
            Err(PortGenerationError::InvalidParameter("spiral_arms"))
        ));
    }

    #[test]
    fn original_minimum_distance_is_fifty_units() {
        let existing = [PortPosition { x: 100.0, y: 100.0 }];
        assert!(!is_valid_system_position(
            &existing,
            PortPosition { x: 149.9, y: 100.0 },
            MIN_SYSTEM_DISTANCE,
        ));
        assert!(is_valid_system_position(
            &existing,
            PortPosition { x: 150.0, y: 100.0 },
            MIN_SYSTEM_DISTANCE,
        ));
    }

    #[test]
    fn probability_buckets_match_documented_percentages() {
        let mut star_counts = [0_usize; 7];
        let mut system_size_counts = [0_usize; 4];
        let mut planet_type_counts = [0_usize; 8];

        for percentile in 0..100 {
            let star_index = match star_type_for_percentile(percentile) {
                PortStarType::RedDwarf => 0,
                PortStarType::YellowStar => 1,
                PortStarType::BlueStar => 2,
                PortStarType::WhiteDwarf => 3,
                PortStarType::RedGiant => 4,
                PortStarType::NeutronStar => 5,
                PortStarType::BlackHole => 6,
            };
            star_counts[star_index] += 1;

            let size_index = match system_size_for_percentile(percentile) {
                PortSystemSize::Small => 0,
                PortSystemSize::Medium => 1,
                PortSystemSize::Large => 2,
                PortSystemSize::Huge => 3,
            };
            system_size_counts[size_index] += 1;

            let planet_index = match planet_type_for_percentile(percentile) {
                PortPlanetType::Rocky => 0,
                PortPlanetType::Desert => 1,
                PortPlanetType::Ocean => 2,
                PortPlanetType::Frozen => 3,
                PortPlanetType::GasGiant => 4,
                PortPlanetType::IceGiant => 5,
                PortPlanetType::Volcanic => 6,
                PortPlanetType::Toxic => 7,
            };
            planet_type_counts[planet_index] += 1;
        }

        assert_eq!(star_counts, [50, 25, 10, 7, 5, 2, 1]);
        assert_eq!(system_size_counts, [40, 35, 20, 5]);
        assert_eq!(planet_type_counts, [35, 15, 15, 10, 10, 7, 5, 3]);
    }

    #[test]
    fn percentage_rng_returns_values_below_one_hundred() {
        let mut rng = DeterministicRng::seeded(0xBADC0FFE);
        for _ in 0..10_000 {
            assert!(random_percent_0_99(&mut rng) < 100);
        }
    }

    #[test]
    fn generated_planets_have_valid_source_ranges() {
        let galaxy =
            GalaxyBuilderPortGenerator::generate(parameters(PortGalaxyShape::Cluster, 50)).unwrap();
        for system in &galaxy.systems {
            assert!((1..=12).contains(&system.planets.len()));
            for (index, planet) in system.planets.iter().enumerate() {
                assert!(planet.name.starts_with(&system.name));
                assert!(planet.size > 0.0);
                assert!(planet.mass > 0.0);
                assert!(planet.orbital_radius > 0.0);
                assert!(planet.minimum_temperature <= planet.maximum_temperature);
                if index > 0 {
                    assert!(system.planets[index - 1].orbital_radius < planet.orbital_radius);
                }
            }
        }
    }

    #[test]
    fn local_travel_lanes_use_the_source_distance_limit_and_all_lane_ids_are_unique() {
        let galaxy =
            GalaxyBuilderPortGenerator::generate(parameters(PortGalaxyShape::Spiral, 100)).unwrap();
        let mut lane_ids = BTreeSet::new();
        for lane in &galaxy.travel_lanes {
            assert!(lane_ids.insert(lane.id));
            assert_ne!(lane.from_system, lane.to_system);
            if !lane.is_backbone {
                assert!(lane.distance <= MAX_TRAVEL_LANE_DISTANCE);
            }
        }
    }

    #[test]
    fn hyperlane_backbone_connects_every_system_bidirectionally() {
        for shape in PortGalaxyShape::ALL {
            let galaxy = GalaxyBuilderPortGenerator::generate(parameters(shape, 200)).unwrap();
            let system_count = galaxy.systems.len();
            let mut adjacency = vec![Vec::new(); system_count];
            let mut backbone_pairs = BTreeSet::new();

            for lane in &galaxy.travel_lanes {
                let from = lane.from_system as usize - 1;
                let to = lane.to_system as usize - 1;
                assert!(from < system_count);
                assert!(to < system_count);
                adjacency[from].push(to);

                if lane.is_backbone {
                    backbone_pairs.insert((from.min(to), from.max(to)));
                }
            }

            assert_eq!(
                backbone_pairs.len(),
                system_count - 1,
                "{} should have exactly N-1 backbone links",
                shape.label()
            );

            for &(first, second) in &backbone_pairs {
                assert!(
                    galaxy.travel_lanes.iter().any(|lane| {
                        lane.is_backbone
                            && lane.from_system == first as u32 + 1
                            && lane.to_system == second as u32 + 1
                    }),
                    "backbone edge must include forward direction"
                );
                assert!(
                    galaxy.travel_lanes.iter().any(|lane| {
                        lane.is_backbone
                            && lane.from_system == second as u32 + 1
                            && lane.to_system == first as u32 + 1
                    }),
                    "backbone edge must include reverse direction"
                );
            }

            let mut visited = vec![false; system_count];
            let mut pending = vec![0_usize];
            visited[0] = true;
            while let Some(current) = pending.pop() {
                for &next in &adjacency[current] {
                    if !visited[next] {
                        visited[next] = true;
                        pending.push(next);
                    }
                }
            }

            assert!(
                visited.into_iter().all(|seen| seen),
                "{} galaxy contains unreachable systems",
                shape.label()
            );
        }
    }
}
