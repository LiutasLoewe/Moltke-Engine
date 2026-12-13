use std::collections::BTreeSet;

use moltke_core::{NodeId, Position3};

use crate::galaxy::{Galaxy, Planet, StarSystem, distance_squared};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SpeciesId(pub u32);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EmpireId(pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeciesTrait {
    Adaptive,
    Industrious,
    Scholarly,
    Resilient,
}

impl SpeciesTrait {
    pub fn label(self) -> &'static str {
        match self {
            Self::Adaptive => "Adaptive",
            Self::Industrious => "Industrious",
            Self::Scholarly => "Scholarly",
            Self::Resilient => "Resilient",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Adaptive => "Adapts more easily to different planetary environments.",
            Self::Industrious => "Has a strong tradition of engineering and production.",
            Self::Scholarly => "Places a high value on science and discovery.",
            Self::Resilient => "Can endure difficult living conditions.",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Species {
    id: SpeciesId,
    name: String,
    traits: Vec<SpeciesTrait>,
}

impl Species {
    pub fn id(&self) -> SpeciesId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn traits(&self) -> &[SpeciesTrait] {
        &self.traits
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Empire {
    id: EmpireId,
    name: String,
    species_id: SpeciesId,
    capital_system: NodeId,
    homeworld_id: u32,
    owned_systems: BTreeSet<NodeId>,
    color: [u8; 3],
}

impl Empire {
    pub fn id(&self) -> EmpireId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn species_id(&self) -> SpeciesId {
        self.species_id
    }

    pub fn capital_system(&self) -> NodeId {
        self.capital_system
    }

    pub fn homeworld_id(&self) -> u32 {
        self.homeworld_id
    }

    pub fn owned_systems(&self) -> &BTreeSet<NodeId> {
        &self.owned_systems
    }

    pub fn color(&self) -> [u8; 3] {
        self.color
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmpireState {
    species: Vec<Species>,
    empires: Vec<Empire>,
}

impl EmpireState {
    pub fn generate(galaxy: &Galaxy) -> Self {
        let homeworlds = habitable_worlds(galaxy);
        let (first_index, second_index) = farthest_pair(&homeworlds);
        let first_homeworld = homeworlds[first_index];
        let second_homeworld = homeworlds[second_index];

        let reserved_capitals = BTreeSet::from([first_homeworld.0, second_homeworld.0]);
        let mut claimed_systems = reserved_capitals.clone();

        let first_owned = starting_territory(
            galaxy,
            first_homeworld.0,
            &reserved_capitals,
            &claimed_systems,
        );
        claimed_systems.extend(first_owned.iter().copied());

        let second_owned = starting_territory(
            galaxy,
            second_homeworld.0,
            &reserved_capitals,
            &claimed_systems,
        );

        let species = vec![
            Species {
                id: SpeciesId(1),
                name: "Terran".to_owned(),
                traits: vec![SpeciesTrait::Adaptive, SpeciesTrait::Industrious],
            },
            Species {
                id: SpeciesId(2),
                name: "Aurelian".to_owned(),
                traits: vec![SpeciesTrait::Scholarly, SpeciesTrait::Resilient],
            },
        ];

        let empires = vec![
            Empire {
                id: EmpireId(1),
                name: "Terran Union".to_owned(),
                species_id: SpeciesId(1),
                capital_system: first_homeworld.0,
                homeworld_id: first_homeworld.1.id,
                owned_systems: first_owned,
                color: [83, 190, 255],
            },
            Empire {
                id: EmpireId(2),
                name: "Aurelian Compact".to_owned(),
                species_id: SpeciesId(2),
                capital_system: second_homeworld.0,
                homeworld_id: second_homeworld.1.id,
                owned_systems: second_owned,
                color: [245, 157, 88],
            },
        ];

        Self { species, empires }
    }

    pub fn species(&self) -> &[Species] {
        &self.species
    }

    pub fn empires(&self) -> &[Empire] {
        &self.empires
    }

    pub fn species_for_empire(&self, empire: &Empire) -> Option<&Species> {
        self.species
            .iter()
            .find(|species| species.id == empire.species_id)
    }

    pub fn owner_of_system(&self, system_id: NodeId) -> Option<&Empire> {
        self.empires
            .iter()
            .find(|empire| empire.owned_systems.contains(&system_id))
    }
}

fn habitable_worlds(galaxy: &Galaxy) -> Vec<(NodeId, &Planet, Position3)> {
    galaxy
        .systems()
        .iter()
        .flat_map(|system| {
            let position = galaxy
                .graph()
                .nodes()
                .get(&system.id)
                .and_then(|node| node.position)
                .expect("generated star systems always have map positions");
            system
                .planets
                .iter()
                .filter(|planet| planet.habitable)
                .map(move |planet| (system.id, planet, position))
        })
        .collect()
}

fn farthest_pair(homeworlds: &[(NodeId, &Planet, Position3)]) -> (usize, usize) {
    let mut best_pair = (0, 1);
    let mut best_distance = 0_u64;

    for left in 0..homeworlds.len() {
        for right in (left + 1)..homeworlds.len() {
            let distance = distance_squared(homeworlds[left].2, homeworlds[right].2);
            if distance > best_distance {
                best_distance = distance;
                best_pair = (left, right);
            }
        }
    }

    best_pair
}

fn starting_territory(
    galaxy: &Galaxy,
    capital: NodeId,
    reserved_capitals: &BTreeSet<NodeId>,
    claimed_systems: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let mut owned = BTreeSet::from([capital]);
    let capital_position = galaxy
        .graph()
        .nodes()
        .get(&capital)
        .and_then(|node| node.position)
        .expect("capital system always has a map position");
    let mut neighbors = Vec::new();

    for edge in galaxy.graph().edges().values() {
        if edge.from != capital
            || reserved_capitals.contains(&edge.to)
            || claimed_systems.contains(&edge.to)
        {
            continue;
        }

        let Some(position) = galaxy
            .graph()
            .nodes()
            .get(&edge.to)
            .and_then(|node| node.position)
        else {
            continue;
        };
        neighbors.push((distance_squared(capital_position, position), edge.to));
    }

    neighbors.sort_unstable();
    for (_, neighbor) in neighbors.into_iter().take(2) {
        owned.insert(neighbor);
    }

    owned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::DEFAULT_SYSTEM_COUNT;

    #[test]
    fn two_empires_have_distinct_habitable_homeworlds_and_species() {
        let galaxy = Galaxy::generate(42, DEFAULT_SYSTEM_COUNT).expect("valid galaxy");
        let state = EmpireState::generate(&galaxy);

        assert_eq!(state.empires().len(), 2);
        assert_eq!(state.species().len(), 2);
        assert_ne!(
            state.empires()[0].capital_system(),
            state.empires()[1].capital_system()
        );

        for empire in state.empires() {
            assert!(empire.owned_systems().contains(&empire.capital_system()));
            let homeworld = galaxy
                .systems()
                .iter()
                .find(|system: &&StarSystem| system.id == empire.capital_system())
                .and_then(|system| {
                    system
                        .planets
                        .iter()
                        .find(|planet| planet.id == empire.homeworld_id())
                })
                .expect("homeworld exists in the capital system");
            assert!(homeworld.habitable);
            assert!(state.species_for_empire(empire).is_some());
        }
    }

    #[test]
    fn starting_territories_do_not_overlap() {
        let galaxy = Galaxy::generate(7, 120).expect("valid galaxy");
        let state = EmpireState::generate(&galaxy);
        let first = state.empires()[0].owned_systems();
        let second = state.empires()[1].owned_systems();

        assert!(first.is_disjoint(second));
        assert!(first.len() <= 3);
        assert!(second.len() <= 3);
        for empire in state.empires() {
            assert_eq!(
                state
                    .owner_of_system(empire.capital_system())
                    .map(Empire::id),
                Some(empire.id())
            );
        }
    }

    #[test]
    fn empire_setup_is_deterministic_for_a_seed() {
        let galaxy_a = Galaxy::generate(99, 150).expect("valid galaxy");
        let galaxy_b = Galaxy::generate(99, 150).expect("valid galaxy");
        assert_eq!(
            EmpireState::generate(&galaxy_a),
            EmpireState::generate(&galaxy_b)
        );
    }
}
