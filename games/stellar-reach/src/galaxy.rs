use std::collections::BTreeSet;

use moltke_core::{
    DeterministicRng, EdgeId, GraphError, MapEdge, MapGraph, MapNode, NodeId, Position3,
};

pub const DEFAULT_SYSTEM_COUNT: usize = 80;
const MIN_SYSTEM_COUNT: usize = 8;
const MAX_SYSTEM_COUNT: usize = 512;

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

            let radial_jitter = random_range(&mut rng, 61) as i64 - 30;
            let tangent_jitter = (random_range(&mut rng, 41) as i64 - 20) * 2;
            let radius = 140 + (sector as i64 * 32) + radial_jitter;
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
                    tags: BTreeSet::from([
                        "star_system".to_owned(),
                        star_class.tag().to_owned(),
                    ]),
                })
                .map_err(GalaxyError::Graph)?;
            positions.push(position);

            let planet_count = (random_range(&mut rng, 6) + 1) as usize;
            let mut planets = Vec::with_capacity(planet_count);
            for planet_index in 0..planet_count {
                let planet_type = match random_range(&mut rng, 6) {
                    0 => PlanetType::Terrestrial,
                    1 => PlanetType::Ocean,
                    2 => PlanetType::Desert,
                    3 => PlanetType::Ice,
                    4 => PlanetType::Barren,
                    _ => PlanetType::GasGiant,
                };
                let can_support_life = matches!(
                    planet_type,
                    PlanetType::Terrestrial | PlanetType::Ocean
                );
                let habitable = can_support_life && random_range(&mut rng, 100) < 65;
                let roman = PLANET_ROMAN_NUMERALS[planet_index];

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

fn add_hyperlanes(graph: &mut MapGraph, positions: &[Position3]) -> Result<(), GalaxyError> {
    let count = positions.len();
    let mut candidates = Vec::with_capacity(count.saturating_mul(count.saturating_sub(1)) / 2);

    for from in 0..count {
        for to in (from + 1)..count {
            candidates.push((distance_squared(positions[from], positions[to]), from, to));
        }
    }
    candidates.sort_unstable();

    // Kruskal's algorithm guarantees every generated system belongs to one network.
    let mut components = DisjointSet::new(count);
    let mut connections = BTreeSet::new();
    for (_, from, to) in &candidates {
        if components.union(*from, *to) {
            connections.insert((*from, *to));
            if connections.len() == count - 1 {
                break;
            }
        }
    }

    // Add each system's two nearest neighbors to create useful route alternatives.
    for from in 0..count {
        let mut nearest: Vec<(u64, usize)> = (0..count)
            .filter(|to| *to != from)
            .map(|to| (distance_squared(positions[from], positions[to]), to))
            .collect();
        nearest.sort_unstable();
        for (_, to) in nearest.into_iter().take(2) {
            connections.insert((from.min(to), from.max(to)));
        }
    }

    let mut next_edge_id = 1_u32;
    for (from, to) in connections {
        let cost = (integer_sqrt(distance_squared(positions[from], positions[to])) / 40 + 1)
            .min(u64::from(u32::MAX)) as u32;

        for (source, target) in [
            (NodeId((from + 1) as u32), NodeId((to + 1) as u32)),
            (NodeId((to + 1) as u32), NodeId((from + 1) as u32)),
        ] {
            graph
                .add_edge(MapEdge {
                    id: EdgeId(next_edge_id),
                    from: source,
                    to: target,
                    base_cost: cost.max(1),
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

fn distance_squared(left: Position3, right: Position3) -> u64 {
    let dx = left.x - right.x;
    let dy = left.y - right.y;
    (dx * dx + dy * dy) as u64
}

fn integer_sqrt(value: u64) -> u64 {
    if value < 2 {
        return value;
    }

    let mut estimate = value;
    let mut next = (estimate + 1) / 2;
    while next < estimate {
        estimate = next;
        next = (estimate + value / estimate) / 2;
    }
    estimate
}

struct DisjointSet {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl DisjointSet {
    fn new(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
            rank: vec![0; count],
        }
    }

    fn find(&mut self, value: usize) -> usize {
        if self.parent[value] != value {
            self.parent[value] = self.find(self.parent[value]);
        }
        self.parent[value]
    }

    fn union(&mut self, left: usize, right: usize) -> bool {
        let mut left_root = self.find(left);
        let mut right_root = self.find(right);
        if left_root == right_root {
            return false;
        }

        if self.rank[left_root] < self.rank[right_root] {
            std::mem::swap(&mut left_root, &mut right_root);
        }
        self.parent[right_root] = left_root;
        if self.rank[left_root] == self.rank[right_root] {
            self.rank[left_root] = self.rank[left_root].saturating_add(1);
        }
        true
    }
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
        for system in galaxy.systems() {
            assert!(system.planets.len() <= PLANET_ROMAN_NUMERALS.len());
            for planet in &system.planets {
                assert!(planet_ids.insert(planet.id));
            }
        }
        galaxy.graph().validate().expect("graph indexes are valid");
    }

    #[test]
    fn invalid_system_counts_are_rejected() {
        assert!(matches!(
            Galaxy::generate(42, 0),
            Err(GalaxyError::InvalidSystemCount(0))
        ));
        assert!(matches!(
            Galaxy::generate(42, MAX_SYSTEM_COUNT + 1),
            Err(GalaxyError::InvalidSystemCount(_))
        ));
    }
}
