//! Transport-independent lockstep coordination.
//!
//! A session waits for one validated command batch from every peer before it
//! advances. Socket transport, authentication, rollback, and reconnect policy
//! belong to a later networking layer and are intentionally not implied here.

use moltke_core::{
    CanonicalStateHash, ClockError, CommandOutcome, PlayerId, QueueError, QueuedCommand,
    Simulation, Tick,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const MAX_COMMANDS_PER_PEER_TICK: usize = 4_096;
const MAX_COMMANDS_PER_TICK: usize = 65_536;
const MAX_RETAINED_HASHES: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LockstepTick {
    pub tick: Tick,
    pub state_hash: CanonicalStateHash,
    pub outcomes: Vec<CommandOutcome>,
}

/// Coordinates deterministic ticks among a fixed set of player IDs.
#[derive(Clone, Debug)]
pub struct LockstepCoordinator {
    peers: BTreeSet<PlayerId>,
    pending: BTreeMap<Tick, BTreeMap<PlayerId, Vec<QueuedCommand>>>,
    completed: BTreeMap<Tick, CanonicalStateHash>,
}

impl LockstepCoordinator {
    pub fn new(peers: impl IntoIterator<Item = PlayerId>) -> Result<Self, LockstepError> {
        let peers: BTreeSet<_> = peers.into_iter().collect();
        if peers.is_empty() {
            return Err(LockstepError::NoPeers);
        }
        Ok(Self {
            peers,
            pending: BTreeMap::new(),
            completed: BTreeMap::new(),
        })
    }

    pub fn peers(&self) -> &BTreeSet<PlayerId> {
        &self.peers
    }

    /// Accepts one atomic peer batch for a future tick. Every command must use
    /// the authenticated peer identity supplied by the transport adapter.
    pub fn submit(
        &mut self,
        peer: PlayerId,
        tick: Tick,
        commands: Vec<QueuedCommand>,
        current_tick: Tick,
    ) -> Result<(), LockstepError> {
        if !self.peers.contains(&peer) {
            return Err(LockstepError::UnknownPeer(peer));
        }
        if tick.0
            != current_tick
                .0
                .checked_add(1)
                .ok_or(LockstepError::TickOverflow)?
        {
            return Err(LockstepError::UnexpectedTick {
                expected: Tick(current_tick.0.saturating_add(1)),
                actual: tick,
            });
        }
        if commands.len() > MAX_COMMANDS_PER_PEER_TICK {
            return Err(LockstepError::TooManyCommands {
                count: commands.len(),
                limit: MAX_COMMANDS_PER_PEER_TICK,
            });
        }
        let mut orders = BTreeSet::new();
        for command in &commands {
            if command.tick != tick || command.player_id != peer {
                return Err(LockstepError::CommandIdentityMismatch(peer));
            }
            if !orders.insert(command.sequence) {
                return Err(LockstepError::DuplicateSequence {
                    peer,
                    sequence: command.sequence,
                });
            }
        }
        let submissions = self.pending.entry(tick).or_default();
        if submissions.contains_key(&peer) {
            return Err(LockstepError::DuplicateSubmission { peer, tick });
        }
        let total = submissions
            .values()
            .map(Vec::len)
            .sum::<usize>()
            .saturating_add(commands.len());
        if total > MAX_COMMANDS_PER_TICK {
            return Err(LockstepError::TooManyCommands {
                count: total,
                limit: MAX_COMMANDS_PER_TICK,
            });
        }
        submissions.insert(peer, commands);
        Ok(())
    }

    pub fn ready(&self, tick: Tick) -> bool {
        self.pending
            .get(&tick)
            .is_some_and(|submissions| submissions.len() == self.peers.len())
    }

    /// Applies a tick only after every peer has submitted. On queueing failure,
    /// submitted batches remain available so the caller can diagnose the
    /// malformed frame without losing peer input.
    pub fn advance(&mut self, simulation: &mut Simulation) -> Result<LockstepTick, LockstepError> {
        let tick = Tick(
            simulation
                .state()
                .tick()
                .0
                .checked_add(1)
                .ok_or(LockstepError::TickOverflow)?,
        );
        if !self.ready(tick) {
            return Err(LockstepError::WaitingForPeers {
                tick,
                received: self.pending.get(&tick).map_or(0, BTreeMap::len),
                required: self.peers.len(),
            });
        }
        let submissions = self
            .pending
            .get(&tick)
            .expect("ready tick has peer submissions");
        let commands = submissions
            .values()
            .flat_map(|commands| commands.iter().cloned())
            .collect::<Vec<_>>();
        simulation
            .schedule_commands(commands)
            .map_err(LockstepError::Queue)?;
        let outcomes = simulation.step().map_err(LockstepError::Clock)?;
        let state_hash = simulation
            .canonical_state_hash()
            .map_err(LockstepError::StateHash)?;
        self.pending.remove(&tick);
        self.completed.insert(tick, state_hash);
        while self.completed.len() > MAX_RETAINED_HASHES {
            self.completed.pop_first();
        }
        Ok(LockstepTick {
            tick,
            state_hash,
            outcomes,
        })
    }

    pub fn verify_hash(
        &self,
        peer: PlayerId,
        tick: Tick,
        peer_hash: CanonicalStateHash,
    ) -> Result<(), LockstepError> {
        if !self.peers.contains(&peer) {
            return Err(LockstepError::UnknownPeer(peer));
        }
        let expected = self
            .completed
            .get(&tick)
            .copied()
            .ok_or(LockstepError::UnknownCompletedTick(tick))?;
        if expected != peer_hash {
            return Err(LockstepError::StateHashMismatch {
                peer,
                tick,
                expected,
                actual: peer_hash,
            });
        }
        Ok(())
    }

    pub fn completed_hash(&self, tick: Tick) -> Option<CanonicalStateHash> {
        self.completed.get(&tick).copied()
    }
}

#[derive(Debug)]
pub enum LockstepError {
    NoPeers,
    UnknownPeer(PlayerId),
    UnexpectedTick {
        expected: Tick,
        actual: Tick,
    },
    CommandIdentityMismatch(PlayerId),
    DuplicateSequence {
        peer: PlayerId,
        sequence: u64,
    },
    DuplicateSubmission {
        peer: PlayerId,
        tick: Tick,
    },
    TooManyCommands {
        count: usize,
        limit: usize,
    },
    WaitingForPeers {
        tick: Tick,
        received: usize,
        required: usize,
    },
    UnknownCompletedTick(Tick),
    StateHashMismatch {
        peer: PlayerId,
        tick: Tick,
        expected: CanonicalStateHash,
        actual: CanonicalStateHash,
    },
    TickOverflow,
    Queue(QueueError),
    Clock(ClockError),
    StateHash(serde_json::Error),
}

impl fmt::Display for LockstepError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "lockstep coordination failed: {self:?}")
    }
}

impl std::error::Error for LockstepError {}

#[cfg(test)]
mod tests {
    use super::*;
    use moltke_core::{CommandAction, CountryId, CountryTag};

    #[test]
    fn tick_waits_for_all_peers_and_hashes_deterministically() {
        let peers = [PlayerId(1), PlayerId(2)];
        let mut coordinator = LockstepCoordinator::new(peers).expect("non-empty peer set");
        let mut simulation = Simulation::new(77);
        let tick = Tick(1);
        let command = QueuedCommand::new(
            tick,
            PlayerId(1),
            1,
            CommandAction::AddCountry {
                country_id: CountryId(1),
                tag: CountryTag::new("AA").expect("valid tag"),
            },
        );
        coordinator
            .submit(PlayerId(1), tick, vec![command], Tick(0))
            .expect("valid frame");
        assert!(matches!(
            coordinator.advance(&mut simulation),
            Err(LockstepError::WaitingForPeers { .. })
        ));
        coordinator
            .submit(PlayerId(2), tick, Vec::new(), Tick(0))
            .expect("empty peer frame");

        let result = coordinator.advance(&mut simulation).expect("ready tick");
        assert_eq!(simulation.state().tick(), tick);
        assert_eq!(result.outcomes.len(), 1);
        coordinator
            .verify_hash(PlayerId(2), tick, result.state_hash)
            .expect("matching hash");
    }

    #[test]
    fn rejects_commands_claiming_a_different_peer_identity() {
        let mut coordinator =
            LockstepCoordinator::new([PlayerId(1), PlayerId(2)]).expect("peer set");
        let command = QueuedCommand::new(
            Tick(1),
            PlayerId(2),
            1,
            CommandAction::AddCountry {
                country_id: CountryId(1),
                tag: CountryTag::new("AA").expect("valid tag"),
            },
        );
        assert!(matches!(
            coordinator.submit(PlayerId(1), Tick(1), vec![command], Tick(0)),
            Err(LockstepError::CommandIdentityMismatch(PlayerId(1)))
        ));
    }
}
