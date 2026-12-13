use std::collections::BTreeMap;

use moltke_core::{Simulation, Tick};
use moltke_events::{EventCatalog, EventEngine};
use moltke_gameplay::{Campaign, GameplayState};

use crate::galaxy::{DEFAULT_SYSTEM_COUNT, Galaxy};

/// One playable campaign session backed by Moltke's authoritative simulation.
pub struct GameSession {
    seed: u64,
    galaxy: Galaxy,
    campaign: Campaign,
    events: EventCatalog,
}

impl GameSession {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            galaxy: Galaxy::generate(seed, DEFAULT_SYSTEM_COUNT)
                .expect("default galaxy configuration is valid"),
            campaign: Campaign::new(Simulation::new(seed), GameplayState::default()),
            events: EventCatalog::default(),
        }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn galaxy(&self) -> &Galaxy {
        &self.galaxy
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
        *self = Self::new(seed);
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

        let advanced_to = session
            .advance_tick()
            .expect("campaign tick should succeed");
        assert_eq!(advanced_to, Tick(1));
        assert_eq!(session.current_tick(), Tick(1));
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
}
