use std::collections::BTreeSet;

use moltke_core::{
    DeterministicRng, EdgeId, GraphError, MapEdge, MapGraph, MapNode, NodeId, Position3,
};

pub const DEFAULT_SYSTEM_COUNT: usize = 80;
pub const MIN_SYSTEM_COUNT: usize = 8;
pub const MAX_SYSTEM_COUNT: usize = 1_500;

const DIRECTIONS: [(i64, i64); 16] = [
    (1000, 0),
    (924, 383),
    (707, 707),
    (383, 924),
    (0, 1000),
    (-383, 924),
    (-707, 707),
    (-924, 383),
    (-1000, 0),
    (-924, -383),
    (-707, -707),
    (-383, -924),
    (0, -1000),
    (383, -924),
    (707, -707),
    (924, -383),
];

const PLANET_ROMAN_NUMERALS: [&str; 6] = ["I", "II", "III", "IV", "V", "VI"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StarClass {
    RedDwarf,
    OrangeDwarf,
    YellowDwarf,
    BlueGiant,
    NeutronStar,
}

impl StarClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::RedDwarf => "Red dwarf",
            Self::OrangeDwarf => "Orange dwarf",
            Self::YellowDwarf => "Yellow dwarf",
            Self::BlueGiant => "Blue giant",
            Self::NeutronStar => "Neutron star",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::RedDwarf => "star_red_dwarf",
            Self::OrangeDwarf => "star_orange_dwarf",
            Self::YellowDwarf => "star_yellow_dwarf",
            Self::BlueGiant => "star_blue_giant",
            Self::NeutronStar => "star_neutron",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::RedDwarf => [245, 112, 91],
            Self::OrangeDwarf => [246, 164, 91],
            Self::YellowDwarf => [255, 224, 135],
            Self::BlueGiant => [117, 184, 255],
            Self::NeutronStar => [190, 167, 255],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanetType {
    Terrestrial,
    Ocean,
    Desert,
    Ice,
    Barren,
    GasGiant,
}

impl PlanetType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Terrestrial => "Terrestrial",
            Self::Ocean => "Ocean",
            Self::Desert => "Desert",
            Self::Ice => "Ice",
            Self::Barren => "Barren",
            Self::GasGiant => "Gas giant",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Planet {
    pub id: u32,
    pub name: String,
    pub planet_type: PlanetType,
    pub size: u8,
    pub habitable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StarSystem {
    pub id: NodeId,
    pub name: String,
    pub star_class: StarClass,
    pub planets: Vec<Planet>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Galaxy {
    seed: u64,
    systems: Vec<StarSystem>,
    graph: MapGraph,
}

impl Galaxy {
    pub fn generate(seed: u64, system_count: usize) -> Result<Self, GalaxyError> {
        if !(MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT).contains(&system_count) {
            return Err(GalaxyError::InvalidSystemCount(system_count));
        }

        let mut rng = DeterministicRng::seeded(seed);
        let mut graph = MapGraph::default();
        let mut systems = Vec::with_capacity(system_count);
        let mut positions = Vec::with_capacity(system_count);
        let mut next_planet_id = 1_u32;

        for index in 0..system_count {
            let system_number =
                u32::try_from(index + 1).map_err(|_| GalaxyError::IdentifierOverflow)?;
            let arm = index % 4;
            let sector = index / 4;
            let direction_index = (arm * 4 + sector) % DIRECTIONS.len();
            let (direction_x, direction_y) = DIRECTIONS[direction_index];

            // Four deterministic spiral arms with bounded jitter keep large galaxies readable.
            let radial_jitter = random_range(&mut rng, 61) as i64 - 30;
            let tangent_jitter = (random_range(&mut rng, 41) as i64 - 20) * 2;
            let radius = 180 + (sector as i64 * 20) + radial_jitter;
            let position = Position3 {
                x: (direction_x * radius - direction_y * tangent_jitter) / 1000,
                y: (direction_y * radius + direction_x * tangent_jitter) / 1000,
                z: random_range(&mut rng, 61) as i64 - 30,
            };

            let star_class = match random_range(&mut rng, 100) {
                0..=54 => StarClass::RedDwarf,
                55..=74 => StarClass::OrangeDwarf,
                75..=92 => StarClass::YellowDwarf,
                93..=97 => StarClass::BlueGiant,
                _ => StarClass::NeutronStar,
            };

            let name = format!("SR-{system_number:04}");
            graph
                .add_node(MapNode {
                    id: NodeId(system_number),
                    key: format!("system_{system_number:04}"),
                    position: Some(position),
                    tags: BTreeSet::from(["star_system".to_owned(), star_class.tag().to_owned()]),
                })
                .map_err(GalaxyError::Graph)?;
            positions.push(position);

            let planet_count = (random_range(&mut rng, 6) + 1) as usize;
            let mut planets = Vec::with_capacity(planet_count);
            for roman in PLANET_ROMAN_NUMERALS.iter().take(planet_count) {
                let planet_type = match random_range(&mut rng, 6) {
                    0 => PlanetType::Terrestrial,
                    1 => PlanetType::Ocean,
                    2 => PlanetType::Desert,
                    3 => PlanetType::Ice,
                    4 => PlanetType::Barren,
                    _ => PlanetType::GasGiant,
                };
                let can_support_life =
                    matches!(planet_type, PlanetType::Terrestrial | PlanetType::Ocean);
                let habitable = can_support_life && random_range(&mut rng, 100) < 65;

                planets.push(Planet {
                    id: next_planet_id,
                    name: format!("{name}-{roman}"),
                    planet_type,
                    size: (random_range(&mut rng, 12) + 1) as u8,
                    habitable,
                });
                next_planet_id = next_planet_id
                    .checked_add(1)
                    .ok_or(GalaxyError::IdentifierOverflow)?;
            }

            systems.push(StarSystem {
                id: NodeId(system_number),
                name,
                star_class,
                planets,
            });
        }

        // Two guaranteed habitable worlds provide reliable starting locations for two empires.
        for system in systems.iter_mut().take(2) {
            let homeworld = system
                .planets
                .first_mut()
                .expect("every generated system has at least one planet");
            homeworld.planet_type = PlanetType::Terrestrial;
            homeworld.habitable = true;
        }

        add_hyperlanes(&mut graph, &positions)?;
        graph.validate().map_err(GalaxyError::Graph)?;

        Ok(Self {
            seed,
            systems,
            graph,
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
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

fn retain_two_nearest(
    nearest: &mut [Option<(u64, usize)>; 2],
    candidate: (u64, usize),
) {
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

    // Keep only two nearest neighbors per system. This avoids allocating and sorting
    // the complete O(n²) candidate-edge list when generating 1,500-system galaxies.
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

    // Dense Prim's algorithm creates a minimum spanning tree in O(n²) time
    // without materializing or sorting every possible edge.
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
        let cost = u32::try_from(distance / 40 + 1)
            .unwrap_or(u32::MAX)
            .max(1);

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
    Graph(GraphError),
}

impl std::fmt::Display for GalaxyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSystemCount(count) => {
                write!(
                    formatter,
                    "galaxy system count must be between {MIN_SYSTEM_COUNT} and {MAX_SYSTEM_COUNT}, got {count}"
                )
            }
            Self::IdentifierOverflow => formatter.write_str("galaxy identifier overflow"),
            Self::Graph(error) => write!(formatter, "galaxy graph error: {error:?}"),
        }
    }
}

impl std::error::Error for GalaxyError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn same_seed_generates_identical_galaxies() {
        let left = Galaxy::generate(12345, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let right = Galaxy::generate(12345, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        assert_eq!(left, right);
    }

    #[test]
    fn different_seeds_generate_different_galaxies() {
        let left = Galaxy::generate(12345, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let right = Galaxy::generate(54321, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        assert_ne!(left, right);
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
    fn generated_systems_have_planets_and_stable_unique_ids() {
        let galaxy = Galaxy::generate(42, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let mut planet_ids = BTreeSet::new();

        assert_eq!(galaxy.systems().len(), DEFAULT_SYSTEM_COUNT);
        assert!(galaxy.total_planets() >= DEFAULT_SYSTEM_COUNT);
        assert!(galaxy.habitable_planets() >= 2);
        for system in galaxy.systems() {
            assert!(system.planets.len() <= PLANET_ROMAN_NUMERALS.len());
            for planet in &system.planets {
                assert!(planet_ids.insert(planet.id));
            }
        }
        galaxy.graph().validate().expect("graph indexes are valid");
    }

    #[test]
    fn maximum_system_count_generates_a_valid_connected_galaxy() {
        let galaxy = Galaxy::generate(2026, MAX_SYSTEM_COUNT).expect("maximum size is supported");
        assert_eq!(galaxy.systems().len(), MAX_SYSTEM_COUNT);
        assert!(galaxy.total_planets() >= MAX_SYSTEM_COUNT);
        assert!(galaxy.graph().edges().len() >= (MAX_SYSTEM_COUNT - 1) * 2);
        galaxy.graph().validate().expect("large graph is valid");

        let path = galaxy
            .graph()
            .shortest_path(NodeId(1), NodeId(MAX_SYSTEM_COUNT as u32), &BTreeMap::new())
            .expect("large graph search succeeds");
        assert!(path.is_some(), "last system must be reachable");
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
