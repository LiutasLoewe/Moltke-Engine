use std::collections::BTreeMap;

use moltke_core::{Simulation, Tick};
use moltke_events::{EventCatalog, EventEngine};
use moltke_gameplay::{Campaign, GameplayState};

use crate::empires::EmpireState;
use crate::galaxy::{DEFAULT_SYSTEM_COUNT, Galaxy, GalaxyError, GalaxyShape};

/// One playable campaign session backed by Moltke's authoritative simulation.
pub struct GameSession {
    seed: u64,
    galaxy: Galaxy,
    empires: EmpireState,
    campaign: Campaign,
    events: EventCatalog,
}

impl GameSession {
    pub fn new(seed: u64) -> Self {
        Self::new_with_system_count(seed, DEFAULT_SYSTEM_COUNT)
            .expect("default galaxy configuration is valid")
    }

    pub fn new_with_system_count(seed: u64, system_count: usize) -> Result<Self, GalaxyError> {
        Self::new_with_configuration(seed, system_count, GalaxyShape::default())
    }

    pub fn new_with_configuration(
        seed: u64,
        system_count: usize,
        shape: GalaxyShape,
    ) -> Result<Self, GalaxyError> {
        let galaxy = Galaxy::generate_with_shape(seed, system_count, shape)?;
        let empires = EmpireState::generate(&galaxy);

        Ok(Self {
            seed,
            galaxy,
            empires,
            campaign: Campaign::new(Simulation::new(seed), GameplayState::default()),
            events: EventCatalog::default(),
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn galaxy(&self) -> &Galaxy {
        &self.galaxy
    }

    pub fn empires(&self) -> &EmpireState {
        &self.empires
    }

    pub fn current_tick(&self) -> Tick {
        self.campaign.simulation().state().tick()
    }

    /// Advances one complete campaign tick through Moltke's event/core/gameplay phases.
    pub fn advance_tick(&mut self) -> Result<Tick, String> {
        let report = self
            .campaign
            .advance_tick(&EventEngine, &self.events, &BTreeMap::new())
            .map_err(|error| error.to_string())?;
        Ok(report.tick)
    }

    pub fn reset(&mut self, seed: u64) {
        self.reset_with_system_count(seed, DEFAULT_SYSTEM_COUNT)
            .expect("default galaxy configuration is valid");
    }

    pub fn reset_with_system_count(
        &mut self,
        seed: u64,
        system_count: usize,
    ) -> Result<(), GalaxyError> {
        self.reset_with_configuration(seed, system_count, GalaxyShape::default())
    }

    pub fn reset_with_configuration(
        &mut self,
        seed: u64,
        system_count: usize,
        shape: GalaxyShape,
    ) -> Result<(), GalaxyError> {
        *self = Self::new_with_configuration(seed, system_count, shape)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_campaign_starts_at_tick_zero_and_advances() {
        let mut session = GameSession::new(42);
        assert_eq!(session.seed(), 42);
        assert_eq!(session.current_tick(), Tick(0));
        assert_eq!(session.galaxy().systems().len(), DEFAULT_SYSTEM_COUNT);
        assert_eq!(session.empires().empires().len(), 2);

        let advanced_to = session
            .advance_tick()
            .expect("campaign tick should succeed");
        assert_eq!(advanced_to, Tick(1));
        assert_eq!(session.current_tick(), Tick(1));
    }

    #[test]
    fn campaign_can_start_with_fifteen_hundred_systems() {
        let session = GameSession::new_with_system_count(31415, 1_500)
            .expect("large campaign should be valid");
        assert_eq!(session.galaxy().systems().len(), 1_500);
        assert_eq!(session.empires().empires().len(), 2);
    }

    #[test]
    fn campaign_can_select_a_galaxy_shape() {
        let session = GameSession::new_with_configuration(123, 120, GalaxyShape::Ring)
            .expect("ring campaign should be valid");
        assert_eq!(session.galaxy().shape(), GalaxyShape::Ring);
    }

    #[test]
    fn reset_recreates_the_campaign_from_a_new_seed() {
        let mut session = GameSession::new(42);
        session.advance_tick().expect("initial tick should succeed");

        session.reset(99);

        assert_eq!(session.seed(), 99);
        assert_eq!(session.current_tick(), Tick(0));
        assert_eq!(session.galaxy().seed(), 99);
    }

    #[test]
    fn invalid_system_count_does_not_replace_the_current_campaign() {
        let mut session = GameSession::new(42);
        let result = session.reset_with_system_count(99, 1);

        assert!(result.is_err());
        assert_eq!(session.seed(), 42);
        assert_eq!(session.galaxy().systems().len(), DEFAULT_SYSTEM_COUNT);
    }
}
