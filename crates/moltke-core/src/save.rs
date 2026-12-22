use crate::Simulation;
use serde::{Deserialize, Serialize};

const SAVE_FORMAT_VERSION: u32 = 6;
const SAVE_FORMAT_V3: u32 = 3;
const SAVE_FORMAT_V4: u32 = 4;
const SAVE_FORMAT_V5: u32 = 5;
const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct SaveHeader {
    format_version: u32,
}

#[derive(Serialize, Deserialize)]
struct SaveEnvelope {
    format_version: u32,
    #[serde(rename = "engine_version")]
    _engine_version: String,
    simulation: Simulation,
}

impl Simulation {
    /// Writes a versioned human-readable save. Ordered maps keep this output
    /// stable for a given engine version and state schema.
    pub fn to_save_json(&self) -> Result<String, SaveError> {
        self.validate_loaded()
            .map_err(|error| SaveError::InvalidState(format!("{error:?}")))?;
        let envelope = SaveEnvelope {
            format_version: SAVE_FORMAT_VERSION,
            _engine_version: ENGINE_VERSION.to_owned(),
            simulation: self.clone(),
        };
        serde_json::to_string_pretty(&envelope).map_err(SaveError::Json)
    }

    /// Loads a save only after checking its format version and state invariants.
    pub fn from_save_json(source: &str) -> Result<Self, SaveError> {
        // Read the version on its own first: a newer format may not fit the
        // current structs, and "unsupported version" is the useful error then.
        let SaveHeader { format_version } =
            serde_json::from_str(source).map_err(SaveError::Json)?;
        if !matches!(
            format_version,
            SAVE_FORMAT_V3 | SAVE_FORMAT_V4 | SAVE_FORMAT_V5 | SAVE_FORMAT_VERSION
        ) {
            return Err(SaveError::UnsupportedFormat(format_version));
        }
        let mut envelope: SaveEnvelope = serde_json::from_str(source).map_err(SaveError::Json)?;
        // Version 4 adds event runtime state; version 5 adds the game calendar;
        // version 6 adds generic entities. Older saves deserialize with default
        // values for newer fields and upgrade when next written.
        envelope
            .simulation
            .rebuild_derived_indexes()
            .map_err(|error| SaveError::InvalidState(format!("{error:?}")))?;
        envelope
            .simulation
            .validate_loaded()
            .map_err(|error| SaveError::InvalidState(format!("{error:?}")))?;
        Ok(envelope.simulation)
    }
}

#[derive(Debug)]
pub enum SaveError {
    Json(serde_json::Error),
    UnsupportedFormat(u32),
    InvalidState(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Json(error) => write!(formatter, "could not read or write save: {error}"),
            SaveError::UnsupportedFormat(version) => {
                write!(formatter, "unsupported save format version {version}")
            }
            SaveError::InvalidState(error) => write!(formatter, "invalid save state: {error}"),
        }
    }
}

impl std::error::Error for SaveError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandAction, CountryId, CountryTag, PlayerId, ProvinceId, QueuedCommand, Tick};
    use serde_json::Value;

    #[test]
    fn older_save_versions_load_defaults_and_upgrade_on_write() {
        let mut simulation = Simulation::new(17);
        simulation
            .schedule_commands(vec![
                QueuedCommand::new(
                    Tick(1),
                    PlayerId(1),
                    0,
                    CommandAction::AddCountry {
                        country_id: CountryId(1),
                        tag: CountryTag::new("AA").expect("valid country tag"),
                    },
                ),
                QueuedCommand::new(
                    Tick(1),
                    PlayerId(1),
                    1,
                    CommandAction::AddProvince {
                        province_id: ProvinceId(11),
                        owner: Some(CountryId(1)),
                    },
                ),
                QueuedCommand::new(
                    Tick(1),
                    PlayerId(1),
                    2,
                    CommandAction::SetCountryStability {
                        country_id: CountryId(1),
                        stability_bp: 650,
                    },
                ),
            ])
            .expect("schedule old-schema state");
        assert!(
            simulation
                .step()
                .expect("advance old-schema state")
                .iter()
                .all(|outcome| outcome.result.is_ok())
        );
        let current_save = simulation.to_save_json().expect("serialize current save");

        for version in [SAVE_FORMAT_V3, SAVE_FORMAT_V4, SAVE_FORMAT_V5] {
            let mut document: Value =
                serde_json::from_str(&current_save).expect("valid current save JSON");
            document["format_version"] = Value::from(version);
            let state = document["simulation"]["state"]
                .as_object_mut()
                .expect("serialized world state");

            if version <= SAVE_FORMAT_V4 {
                state.remove("calendar");
            }
            if version <= SAVE_FORMAT_V3 {
                state.remove("event_runtime");
            }
            if version <= SAVE_FORMAT_V5 {
                state.remove("entity_store");
            }

            let older_save = serde_json::to_string(&document).expect("serialize old save fixture");
            let loaded = Simulation::from_save_json(&older_save)
                .unwrap_or_else(|error| panic!("load save version {version}: {error}"));
            assert_eq!(loaded, simulation, "save version {version} migration");

            let upgraded: Value =
                serde_json::from_str(&loaded.to_save_json().expect("serialize upgraded save"))
                    .expect("valid upgraded save JSON");
            assert_eq!(upgraded["format_version"], Value::from(SAVE_FORMAT_VERSION));
        }
    }

    #[test]
    fn newer_saves_with_an_unknown_layout_report_their_version() {
        assert!(matches!(
            Simulation::from_save_json(r#"{"format_version": 99, "world": []}"#),
            Err(SaveError::UnsupportedFormat(99))
        ));
    }

    #[test]
    fn unsupported_save_versions_are_rejected() {
        let mut document: Value = serde_json::from_str(
            &Simulation::new(17)
                .to_save_json()
                .expect("serialize current save"),
        )
        .expect("valid current save JSON");
        document["format_version"] = Value::from(SAVE_FORMAT_V5 + 2);
        let source = serde_json::to_string(&document).expect("serialize unsupported save");

        assert!(matches!(
            Simulation::from_save_json(&source),
            Err(SaveError::UnsupportedFormat(7))
        ));
    }
}
