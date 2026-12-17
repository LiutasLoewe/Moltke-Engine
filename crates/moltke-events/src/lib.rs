//! Data-driven triggers, events, and player choices.
//!
//! Event definitions are immutable game content. Pending choices, cooldowns,
//! and once-only completion state live in `moltke-core` and therefore travel
//! with normal simulation saves.

use moltke_content::{ContentError, parse_toml};
use moltke_core::{
    CommandAction, EventId, EventInstanceId, EventStateError, PlayerId, QueueError, QueuedCommand,
    Simulation, Tick, TriggerError, TriggerExpr,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventOption {
    pub id: String,
    pub localization_key: String,
    #[serde(default)]
    pub effects: Vec<CommandAction>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventDefinition {
    pub id: EventId,
    pub recipient: PlayerId,
    pub trigger: TriggerExpr,
    /// Optional named hook. Hook-bound events are considered only when the
    /// host explicitly dispatches this action.
    #[serde(default)]
    pub on_action: Option<String>,
    #[serde(default = "default_once")]
    pub once: bool,
    #[serde(default)]
    pub cooldown_ticks: Option<u64>,
    /// Optional geometric hazard interval. A value of N gives the event a
    /// deterministic seeded probability of 1/N on each eligible tick.
    #[serde(default)]
    pub mean_time_to_happen_ticks: Option<u64>,
    pub options: Vec<EventOption>,
}

fn default_once() -> bool {
    true
}

impl EventDefinition {
    fn validate(&self) -> Result<(), EventCatalogError> {
        EventId::new(self.id.as_str()).map_err(EventCatalogError::InvalidEventId)?;
        self.trigger
            .validate()
            .map_err(EventCatalogError::Trigger)?;
        if self
            .on_action
            .as_deref()
            .is_some_and(|action| !valid_action_id(action))
        {
            return Err(EventCatalogError::InvalidOnAction(self.id.clone()));
        }
        if self.options.is_empty() {
            return Err(EventCatalogError::NoOptions(self.id.clone()));
        }
        if self.options.len() > 4_095 {
            return Err(EventCatalogError::TooManyOptions(self.id.clone()));
        }
        if !self.once && self.cooldown_ticks.is_none_or(|cooldown| cooldown == 0) {
            return Err(EventCatalogError::RepeatNeedsCooldown(self.id.clone()));
        }
        if self.mean_time_to_happen_ticks == Some(0) {
            return Err(EventCatalogError::InvalidMeanTimeToHappen(self.id.clone()));
        }
        let mut ids = std::collections::BTreeSet::new();
        for option in &self.options {
            if !valid_option_id(&option.id) || !ids.insert(option.id.as_str()) {
                return Err(EventCatalogError::InvalidOptionId {
                    event_id: self.id.clone(),
                    option_id: option.id.clone(),
                });
            }
            if option.localization_key.trim().is_empty() {
                return Err(EventCatalogError::EmptyLocalizationKey(self.id.clone()));
            }
        }
        Ok(())
    }
}

fn valid_option_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
        })
}

fn valid_action_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
        })
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventCatalog {
    definitions: BTreeMap<EventId, EventDefinition>,
}

impl EventCatalog {
    pub fn insert(&mut self, definition: EventDefinition) -> Result<(), EventCatalogError> {
        definition.validate()?;
        if self.definitions.contains_key(&definition.id) {
            return Err(EventCatalogError::DuplicateEvent(definition.id));
        }
        self.definitions.insert(definition.id.clone(), definition);
        Ok(())
    }

    pub fn get(&self, id: &EventId) -> Option<&EventDefinition> {
        self.definitions.get(id)
    }

    pub fn definitions(&self) -> &BTreeMap<EventId, EventDefinition> {
        &self.definitions
    }

    pub fn from_toml(path: &str, source: &str) -> Result<Self, EventLoadError> {
        let file: EventFile = parse_toml(path, source).map_err(EventLoadError::Content)?;
        let mut catalog = Self::default();
        for definition in file.events {
            catalog
                .insert(definition)
                .map_err(EventLoadError::Catalog)?;
        }
        Ok(catalog)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionDefinition {
    pub id: String,
    pub recipient: PlayerId,
    pub localization_key: String,
    pub trigger: TriggerExpr,
    #[serde(default = "default_once")]
    pub once: bool,
    #[serde(default)]
    pub cooldown_ticks: Option<u64>,
    pub effects: Vec<CommandAction>,
}

impl DecisionDefinition {
    fn validate(&self) -> Result<(), DecisionCatalogError> {
        if !valid_action_id(&self.id) {
            return Err(DecisionCatalogError::InvalidId(self.id.clone()));
        }
        self.trigger
            .validate()
            .map_err(DecisionCatalogError::Trigger)?;
        if self.localization_key.trim().is_empty() {
            return Err(DecisionCatalogError::EmptyLocalizationKey(self.id.clone()));
        }
        if self.effects.is_empty() {
            return Err(DecisionCatalogError::NoEffects(self.id.clone()));
        }
        if !self.once && self.cooldown_ticks.is_none_or(|cooldown| cooldown == 0) {
            return Err(DecisionCatalogError::RepeatNeedsCooldown(self.id.clone()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DecisionCatalog {
    definitions: BTreeMap<String, DecisionDefinition>,
}

impl DecisionCatalog {
    pub fn insert(&mut self, definition: DecisionDefinition) -> Result<(), DecisionCatalogError> {
        definition.validate()?;
        if self.definitions.contains_key(&definition.id) {
            return Err(DecisionCatalogError::DuplicateDecision(definition.id));
        }
        self.definitions.insert(definition.id.clone(), definition);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&DecisionDefinition> {
        self.definitions.get(id)
    }

    pub fn definitions(&self) -> &BTreeMap<String, DecisionDefinition> {
        &self.definitions
    }

    pub fn from_toml(path: &str, source: &str) -> Result<Self, DecisionLoadError> {
        let file: DecisionFile = parse_toml(path, source).map_err(DecisionLoadError::Content)?;
        let mut catalog = Self::default();
        for definition in file.decisions {
            catalog
                .insert(definition)
                .map_err(DecisionLoadError::Catalog)?;
        }
        Ok(catalog)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionFile {
    #[serde(default)]
    decisions: Vec<DecisionDefinition>,
}

/// Serializable per-player decision cooldowns and once-only use history.
/// Hosts should store this alongside their game save.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionHistory {
    last_used_ticks: BTreeMap<String, BTreeMap<u32, Tick>>,
}

impl DecisionHistory {
    pub fn last_used(&self, decision_id: &str, player_id: PlayerId) -> Option<Tick> {
        self.last_used_ticks
            .get(decision_id)
            .and_then(|players| players.get(&player_id.0))
            .copied()
    }

    fn can_execute(&self, definition: &DecisionDefinition, player_id: PlayerId, now: Tick) -> bool {
        let Some(last_used) = self.last_used(&definition.id, player_id) else {
            return true;
        };
        if definition.once {
            return false;
        }
        let cooldown = definition.cooldown_ticks.unwrap_or(0);
        now.0 >= last_used.0.saturating_add(cooldown)
    }

    fn record_use(&mut self, decision_id: &str, player_id: PlayerId, tick: Tick) {
        self.last_used_ticks
            .entry(decision_id.to_owned())
            .or_default()
            .insert(player_id.0, tick);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DecisionEngine;

impl DecisionEngine {
    pub fn is_available(
        &self,
        simulation: &mut Simulation,
        catalog: &DecisionCatalog,
        history: &DecisionHistory,
        decision_id: &str,
        player_id: PlayerId,
    ) -> Result<bool, DecisionEngineError> {
        let definition = catalog
            .get(decision_id)
            .ok_or_else(|| DecisionEngineError::UnknownDecision(decision_id.to_owned()))?;
        if definition.recipient != player_id {
            return Err(DecisionEngineError::WrongRecipient {
                decision_id: decision_id.to_owned(),
                expected: definition.recipient,
                actual: player_id,
            });
        }
        let now = simulation.state().tick();
        if !history.can_execute(definition, player_id, now) {
            return Ok(false);
        }
        definition
            .trigger
            .evaluate(simulation.state_mut())
            .map_err(DecisionEngineError::Trigger)
    }

    pub fn execute(
        &self,
        simulation: &mut Simulation,
        catalog: &DecisionCatalog,
        history: &mut DecisionHistory,
        decision_id: &str,
        player_id: PlayerId,
        first_sequence: u64,
    ) -> Result<Vec<QueuedCommand>, DecisionEngineError> {
        let definition = catalog
            .get(decision_id)
            .ok_or_else(|| DecisionEngineError::UnknownDecision(decision_id.to_owned()))?;
        if definition.recipient != player_id {
            return Err(DecisionEngineError::WrongRecipient {
                decision_id: decision_id.to_owned(),
                expected: definition.recipient,
                actual: player_id,
            });
        }
        let now = simulation.state().tick();
        if !history.can_execute(definition, player_id, now) {
            return Err(DecisionEngineError::Unavailable(decision_id.to_owned()));
        }
        let triggered = definition
            .trigger
            .evaluate(simulation.state_mut())
            .map_err(DecisionEngineError::Trigger)?;
        if !triggered {
            return Err(DecisionEngineError::Unavailable(decision_id.to_owned()));
        }

        let target_tick = Tick(
            now.0
                .checked_add(1)
                .ok_or(DecisionEngineError::TickOverflow)?,
        );
        let mut commands = Vec::with_capacity(definition.effects.len());
        for (offset, action) in definition.effects.iter().enumerate() {
            let sequence = first_sequence
                .checked_add(
                    u64::try_from(offset).map_err(|_| DecisionEngineError::SequenceOverflow)?,
                )
                .ok_or(DecisionEngineError::SequenceOverflow)?;
            commands.push(QueuedCommand::new(
                target_tick,
                player_id,
                sequence,
                action.clone(),
            ));
        }

        simulation
            .schedule_commands(commands.clone())
            .map_err(DecisionEngineError::Queue)?;
        history.record_use(decision_id, player_id, now);
        Ok(commands)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventFile {
    #[serde(default)]
    events: Vec<EventDefinition>,
}

/// Runs event triggers at a simulation boundary and turns player choices into
/// atomically queued simulation commands.
#[derive(Clone, Copy, Debug, Default)]
pub struct EventEngine;

impl EventEngine {
    pub fn evaluate(
        &self,
        simulation: &mut Simulation,
        catalog: &EventCatalog,
    ) -> Result<Vec<QueuedCommand>, EventEngineError> {
        self.evaluate_matching(simulation, catalog, None)
    }

    /// Dispatches a named deterministic hook. Hosts choose when hooks fire,
    /// such as after a yearly phase or a province transfer.
    pub fn dispatch_on_action(
        &self,
        simulation: &mut Simulation,
        catalog: &EventCatalog,
        action: &str,
    ) -> Result<Vec<QueuedCommand>, EventEngineError> {
        if !valid_action_id(action) {
            return Err(EventEngineError::InvalidOnAction(action.to_owned()));
        }
        self.evaluate_matching(simulation, catalog, Some(action))
    }

    fn evaluate_matching(
        &self,
        simulation: &mut Simulation,
        catalog: &EventCatalog,
        on_action: Option<&str>,
    ) -> Result<Vec<QueuedCommand>, EventEngineError> {
        let now = simulation.state().tick();
        let target_tick = Tick(now.0.checked_add(1).ok_or(EventEngineError::TickOverflow)?);
        // Player zero is reserved for deterministic engine-generated commands.
        let system_player = PlayerId(0);
        let mut used_sequences: BTreeSet<u64> = simulation
            .queued_commands()
            .iter()
            .filter(|command| command.tick == target_tick && command.player_id == system_player)
            .map(|command| command.sequence)
            .collect();
        let already_queued: BTreeSet<EventId> = simulation
            .queued_commands()
            .iter()
            .filter_map(|command| {
                if command.tick != target_tick {
                    return None;
                }
                match &command.action {
                    CommandAction::OpenEvent { event_id, .. } => Some(event_id.clone()),
                    _ => None,
                }
            })
            .collect();
        let mut next_sequence = 0_u64;
        let mut commands = Vec::new();
        for definition in catalog.definitions.values() {
            if definition.on_action.as_deref() != on_action {
                continue;
            }
            if already_queued.contains(&definition.id) {
                continue;
            }
            let can_fire = simulation.state().event_runtime().can_fire(
                &definition.id,
                now,
                definition.once,
                definition.cooldown_ticks,
            );
            if !can_fire {
                continue;
            }
            let triggered = definition
                .trigger
                .evaluate(simulation.state_mut())
                .map_err(EventEngineError::Trigger)?;
            if triggered
                && definition
                    .mean_time_to_happen_ticks
                    .is_none_or(|mean| mtth_roll_passes(simulation, mean))
            {
                while used_sequences.contains(&next_sequence) {
                    next_sequence = next_sequence
                        .checked_add(1)
                        .ok_or(EventEngineError::SequenceOverflow)?;
                }
                let sequence = next_sequence;
                used_sequences.insert(sequence);
                commands.push(QueuedCommand::new(
                    target_tick,
                    system_player,
                    sequence,
                    CommandAction::OpenEvent {
                        event_id: definition.id.clone(),
                        recipient: definition.recipient,
                        once: definition.once,
                        cooldown_ticks: definition.cooldown_ticks,
                    },
                ));
            }
        }
        simulation
            .schedule_commands(commands.clone())
            .map_err(EventEngineError::Queue)?;
        Ok(commands)
    }

    pub fn choose(
        &self,
        simulation: &mut Simulation,
        catalog: &EventCatalog,
        instance_id: EventInstanceId,
        player_id: PlayerId,
        option_id: &str,
        first_sequence: u64,
    ) -> Result<Vec<QueuedCommand>, EventEngineError> {
        let pending = simulation
            .state()
            .event_runtime()
            .pending()
            .get(&instance_id)
            .cloned()
            .ok_or(EventEngineError::UnknownInstance(instance_id))?;
        let already_submitted = simulation.queued_commands().iter().any(|command| {
            matches!(&command.action, CommandAction::ResolveEvent { instance_id: queued_id } if *queued_id == instance_id)
        });
        if already_submitted {
            return Err(EventEngineError::ChoiceAlreadySubmitted(instance_id));
        }
        if pending.recipient != player_id {
            return Err(EventEngineError::WrongRecipient {
                instance_id,
                expected: pending.recipient,
                actual: player_id,
            });
        }
        let definition = catalog
            .get(&pending.event_id)
            .ok_or_else(|| EventEngineError::MissingDefinition(pending.event_id.clone()))?;
        let option = definition
            .options
            .iter()
            .find(|option| option.id == option_id)
            .ok_or_else(|| EventEngineError::UnknownOption {
                event_id: pending.event_id.clone(),
                option_id: option_id.to_owned(),
            })?;

        let target_tick = Tick(
            simulation
                .state()
                .tick()
                .0
                .checked_add(1)
                .ok_or(EventEngineError::TickOverflow)?,
        );
        let mut commands = Vec::with_capacity(option.effects.len() + 1);
        commands.push(QueuedCommand::new(
            target_tick,
            player_id,
            first_sequence,
            CommandAction::ResolveEvent { instance_id },
        ));
        for (offset, action) in option.effects.iter().enumerate() {
            let sequence = first_sequence
                .checked_add(u64::try_from(offset).map_err(|_| EventEngineError::SequenceOverflow)?)
                .and_then(|sequence| sequence.checked_add(1))
                .ok_or(EventEngineError::SequenceOverflow)?;
            commands.push(QueuedCommand::new(
                target_tick,
                player_id,
                sequence,
                action.clone(),
            ));
        }

        simulation
            .schedule_commands(commands.clone())
            .map_err(EventEngineError::Queue)?;
        Ok(commands)
    }
}

fn mtth_roll_passes(simulation: &mut Simulation, mean_ticks: u64) -> bool {
    let rejection_threshold = mean_ticks.wrapping_neg() % mean_ticks;
    loop {
        let draw = simulation.state_mut().random_u64();
        if draw >= rejection_threshold {
            return draw.is_multiple_of(mean_ticks);
        }
    }
}

#[derive(Debug)]
pub enum EventCatalogError {
    InvalidEventId(EventStateError),
    Trigger(TriggerError),
    DuplicateEvent(EventId),
    NoOptions(EventId),
    RepeatNeedsCooldown(EventId),
    InvalidMeanTimeToHappen(EventId),
    TooManyOptions(EventId),
    InvalidOptionId {
        event_id: EventId,
        option_id: String,
    },
    EmptyLocalizationKey(EventId),
    InvalidOnAction(EventId),
}

#[derive(Debug)]
pub enum DecisionCatalogError {
    InvalidId(String),
    DuplicateDecision(String),
    Trigger(TriggerError),
    EmptyLocalizationKey(String),
    NoEffects(String),
    RepeatNeedsCooldown(String),
}

#[derive(Debug)]
pub enum DecisionLoadError {
    Content(ContentError),
    Catalog(DecisionCatalogError),
}

#[derive(Debug)]
pub enum DecisionEngineError {
    Trigger(TriggerError),
    Queue(QueueError),
    UnknownDecision(String),
    WrongRecipient {
        decision_id: String,
        expected: PlayerId,
        actual: PlayerId,
    },
    Unavailable(String),
    TickOverflow,
    SequenceOverflow,
}

#[derive(Debug)]
pub enum EventLoadError {
    Content(ContentError),
    Catalog(EventCatalogError),
}

#[derive(Debug)]
pub enum EventEngineError {
    Trigger(TriggerError),
    Queue(QueueError),
    UnknownInstance(EventInstanceId),
    MissingDefinition(EventId),
    WrongRecipient {
        instance_id: EventInstanceId,
        expected: PlayerId,
        actual: PlayerId,
    },
    UnknownOption {
        event_id: EventId,
        option_id: String,
    },
    ChoiceAlreadySubmitted(EventInstanceId),
    TickOverflow,
    SequenceOverflow,
    InvalidOnAction(String),
}

impl fmt::Display for EventCatalogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid event catalog: {self:?}")
    }
}

impl std::error::Error for EventCatalogError {}

impl fmt::Display for DecisionCatalogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid decision catalog: {self:?}")
    }
}

impl std::error::Error for DecisionCatalogError {}

impl fmt::Display for DecisionLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Content(error) => write!(formatter, "decision content error: {error}"),
            Self::Catalog(error) => write!(formatter, "decision definition error: {error}"),
        }
    }
}

impl std::error::Error for DecisionLoadError {}

impl fmt::Display for DecisionEngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trigger(error) => write!(formatter, "decision trigger failed: {error:?}"),
            Self::Queue(error) => {
                write!(formatter, "decision effects could not be queued: {error:?}")
            }
            Self::UnknownDecision(id) => write!(formatter, "unknown decision {id:?}"),
            Self::WrongRecipient {
                decision_id,
                expected,
                actual,
            } => write!(
                formatter,
                "player {} cannot use decision {decision_id:?} assigned to player {}",
                actual.0, expected.0
            ),
            Self::Unavailable(id) => write!(formatter, "decision {id:?} is unavailable"),
            Self::TickOverflow => {
                formatter.write_str("simulation tick overflow while queuing decision effects")
            }
            Self::SequenceOverflow => {
                formatter.write_str("command sequence overflow while queuing decision effects")
            }
        }
    }
}

impl std::error::Error for DecisionEngineError {}

impl fmt::Display for EventLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Content(error) => write!(formatter, "event content error: {error}"),
            Self::Catalog(error) => write!(formatter, "event definition error: {error}"),
        }
    }
}

impl std::error::Error for EventLoadError {}

impl fmt::Display for EventEngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trigger(error) => write!(formatter, "event trigger failed: {error:?}"),
            Self::Queue(error) => write!(formatter, "event effects could not be queued: {error:?}"),
            Self::UnknownInstance(id) => {
                write!(formatter, "unknown pending event instance {}", id.0)
            }
            Self::MissingDefinition(id) => {
                write!(formatter, "event definition {:?} is missing", id.as_str())
            }
            Self::WrongRecipient {
                instance_id,
                expected,
                actual,
            } => write!(
                formatter,
                "player {} cannot choose event instance {} assigned to player {}",
                actual.0, instance_id.0, expected.0
            ),
            Self::UnknownOption {
                event_id,
                option_id,
            } => write!(
                formatter,
                "event {:?} has no option {option_id:?}",
                event_id.as_str()
            ),
            Self::ChoiceAlreadySubmitted(id) => write!(
                formatter,
                "a choice is already queued for event instance {}",
                id.0
            ),
            Self::TickOverflow => {
                formatter.write_str("simulation tick overflow while queuing event effects")
            }
            Self::SequenceOverflow => {
                formatter.write_str("command sequence overflow while queuing event effects")
            }
            Self::InvalidOnAction(action) => {
                write!(formatter, "invalid on-action identifier: {action:?}")
            }
        }
    }
}

impl std::error::Error for EventEngineError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision_definition(
        id: &str,
        once: bool,
        cooldown_ticks: Option<u64>,
        trigger: TriggerExpr,
    ) -> DecisionDefinition {
        DecisionDefinition {
            id: id.to_owned(),
            recipient: PlayerId(1),
            localization_key: format!("decision.{id}"),
            trigger,
            once,
            cooldown_ticks,
            effects: vec![CommandAction::CreateEntity {
                entity_id: moltke_core::EntityId(10),
            }],
        }
    }

    fn event_with_mtth(mean_time_to_happen_ticks: u64) -> EventDefinition {
        EventDefinition {
            id: EventId::new("test_event").expect("valid event id"),
            recipient: PlayerId(1),
            trigger: TriggerExpr::Always,
            on_action: None,
            once: true,
            cooldown_ticks: None,
            mean_time_to_happen_ticks: Some(mean_time_to_happen_ticks),
            options: vec![EventOption {
                id: "accept".to_owned(),
                localization_key: "event.test.accept".to_owned(),
                effects: Vec::new(),
            }],
        }
    }

    #[test]
    fn one_tick_mean_time_triggers_immediately() {
        let mut catalog = EventCatalog::default();
        catalog
            .insert(event_with_mtth(1))
            .expect("valid event definition");
        let commands = EventEngine
            .evaluate(&mut Simulation::new(11), &catalog)
            .expect("valid event evaluation");
        assert_eq!(commands.len(), 1);
    }

    #[test]
    fn zero_mean_time_is_rejected() {
        let mut catalog = EventCatalog::default();
        assert!(matches!(
            catalog.insert(event_with_mtth(0)),
            Err(EventCatalogError::InvalidMeanTimeToHappen(_))
        ));
    }

    #[test]
    fn on_action_events_fire_only_when_the_named_hook_is_dispatched() {
        let catalog = EventCatalog::from_toml(
            "events.toml",
            r#"
                [[events]]
                id = "yearly_event"
                recipient = 1
                on_action = "calendar.yearly"
                trigger = { op = "always" }

                [[events.options]]
                id = "accept"
                localization_key = "event.yearly.accept"
            "#,
        )
        .expect("valid event file");

        let mut simulation = Simulation::new(31);
        assert!(
            EventEngine
                .evaluate(&mut simulation, &catalog)
                .expect("regular evaluation")
                .is_empty()
        );
        assert!(
            EventEngine
                .dispatch_on_action(&mut simulation, &catalog, "calendar.monthly")
                .expect("unmatched hook")
                .is_empty()
        );
        assert_eq!(
            EventEngine
                .dispatch_on_action(&mut simulation, &catalog, "calendar.yearly")
                .expect("matching hook")
                .len(),
            1
        );
    }

    #[test]
    fn invalid_on_action_identifiers_are_rejected() {
        let mut definition = event_with_mtth(1);
        definition.on_action = Some("Calendar.Yearly".to_owned());
        assert!(matches!(
            EventCatalog::default().insert(definition),
            Err(EventCatalogError::InvalidOnAction(_))
        ));
    }

    #[test]
    fn decision_content_executes_once_and_history_round_trips() {
        let catalog = DecisionCatalog::from_toml(
            "decisions.toml",
            r#"
                [[decisions]]
                id = "found_outpost"
                recipient = 1
                localization_key = "decision.found_outpost"
                trigger = { op = "always" }
                effects = [{ CreateEntity = { entity_id = 10 } }]
            "#,
        )
        .expect("valid decision file");
        let engine = DecisionEngine;
        let mut simulation = Simulation::new(12);
        let player = PlayerId(1);
        let mut history = DecisionHistory::default();
        assert!(
            engine
                .is_available(&mut simulation, &catalog, &history, "found_outpost", player)
                .expect("decision availability")
        );

        let commands = engine
            .execute(
                &mut simulation,
                &catalog,
                &mut history,
                "found_outpost",
                player,
                40,
            )
            .expect("execute decision");
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].tick, Tick(1));
        assert_eq!(commands[0].sequence, 40);
        assert_eq!(simulation.queued_commands(), commands);
        assert!(matches!(
            engine.execute(
                &mut simulation,
                &catalog,
                &mut history,
                "found_outpost",
                player,
                41,
            ),
            Err(DecisionEngineError::Unavailable(_))
        ));

        let serialized = serde_json::to_string(&history).expect("serialize decision history");
        let restored: DecisionHistory =
            serde_json::from_str(&serialized).expect("restore decision history");
        assert_eq!(restored, history);
        assert_eq!(restored.last_used("found_outpost", player), Some(Tick(0)));
    }

    #[test]
    fn repeating_decisions_wait_for_both_trigger_and_cooldown() {
        let mut catalog = DecisionCatalog::default();
        catalog
            .insert(decision_definition(
                "publish_report",
                false,
                Some(2),
                TriggerExpr::TickAtLeast(Tick(2)),
            ))
            .expect("valid repeating decision");
        let engine = DecisionEngine;
        let mut simulation = Simulation::new(13);
        let mut history = DecisionHistory::default();
        assert!(matches!(
            engine.execute(
                &mut simulation,
                &catalog,
                &mut history,
                "publish_report",
                PlayerId(1),
                0,
            ),
            Err(DecisionEngineError::Unavailable(_))
        ));
        simulation.step().expect("advance to tick one");
        simulation.step().expect("advance to tick two");
        engine
            .execute(
                &mut simulation,
                &catalog,
                &mut history,
                "publish_report",
                PlayerId(1),
                0,
            )
            .expect("triggered decision");
        assert!(
            !engine
                .is_available(
                    &mut simulation,
                    &catalog,
                    &history,
                    "publish_report",
                    PlayerId(1),
                )
                .expect("cooldown state")
        );
        simulation.step().expect("advance to tick three");
        assert!(
            !engine
                .is_available(
                    &mut simulation,
                    &catalog,
                    &history,
                    "publish_report",
                    PlayerId(1),
                )
                .expect("cooldown remains active")
        );
        simulation.step().expect("advance to tick four");
        assert!(
            engine
                .is_available(
                    &mut simulation,
                    &catalog,
                    &history,
                    "publish_report",
                    PlayerId(1),
                )
                .expect("cooldown elapsed")
        );
    }
}
