use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, Vec2};
use moltke_ai::{rank_candidates, UtilityCandidate, UtilityWeights};
use moltke_content::{
    resolve_mod_order, GameManifest, ModManifest, SystemRegistry,
    VirtualFileSystem,
};
use moltke_core::{
    CalendarConfig, CommandAction, ComponentValue, CountryId, CountryTag, EntityId, EventId,
    Fixed, FixedStepClock, MapGraph, MapNode, PlayerId, Position3, ProvinceId, QueuedCommand,
    Replay, Simulation, StatId, Tick, TriggerExpr, WorldState,
};
use moltke_events::{EventCatalog, EventDefinition, EventEngine, EventOption};
use moltke_gameplay::{
    Battle, Campaign, GameplayModule, GameplayState, Mission, PopulationGroup, ProductionRule,
    ResourceId, Technology, TradeRoute, Treaty, UnitStack, UnitStackId, War,
};
use moltke_map::{generate_grid, import_region_map, GridConfig, RegionDefinition, Rgb, RgbRaster};
use moltke_modding::LuaSandbox;
use moltke_net::LockstepCoordinator;
use moltke_presentation::{MapModeDefinition, MapModeId, MapRenderSnapshot, NodeStyle};
use moltke_runtime::{RuntimeHost, RuntimeSystem, SystemContext};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

const PLAYER: PlayerId = PlayerId(1);
const RIVAL_PLAYER: PlayerId = PlayerId(2);
const EMPIRE_ID: CountryId = CountryId(1);
const RIVAL_ID: CountryId = CountryId(2);
const EMPIRE_ENTITY: EntityId = EntityId(100);
const RIVAL_ENTITY: EntityId = EntityId(200);
const SCOUT_ID: UnitStackId = UnitStackId(1);
const SAVE_FILE: &str = "stellar-dominion-save.json";
const DEFAULT_GALAXY_SEED: u64 = 0x51_7E_11_A2;
const GALAXY_META_ENTITY: EntityId = EntityId(300);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Screen {
    Galaxy,
    Empire,
    Research,
    Diplomacy,
    EngineLab,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GalaxyMode {
    Political,
    Resources,
    Exploration,
}

impl GalaxyMode {
    fn label(self) -> &'static str {
        match self {
            Self::Political => "Political",
            Self::Resources => "Resources",
            Self::Exploration => "Exploration",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Political => "political",
            Self::Resources => "resources",
            Self::Exploration => "exploration",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StarSystem {
    id: u32,
    name: &'static str,
    x: i64,
    y: i64,
    energy: i64,
    minerals: i64,
    science: i64,
    population: u64,
    description: &'static str,
}

struct Game {
    campaign: Campaign,
    event_engine: EventEngine,
    event_catalog: EventCatalog,
    clock: FixedStepClock,
    last_frame: Instant,
    systems: Vec<StarSystem>,
    selected_system: u32,
    screen: Screen,
    galaxy_mode: GalaxyMode,
    resource_ids: [ResourceId; 4],
    research_progress: BTreeMap<String, u64>,
    mission_progress: u64,
    mission_completed: bool,
    sequence: u64,
    save_path: String,
    message: String,
    last_hash: String,
    galaxy_seed: u64,
    engine_probe_results: Vec<(String, String)>,
}

impl Game {
    fn new() -> Self {
        Self::new_with_seed(DEFAULT_GALAXY_SEED)
    }

    fn new_with_seed(galaxy_seed: u64) -> Self {
        let galaxy_seed = galaxy_seed & i64::MAX as u64;
        let (systems, graph) = generate_galaxy(galaxy_seed);
        let mut simulation = Simulation::new(galaxy_seed);
        *simulation.state_mut().map_graph_mut() = graph;
        simulation.set_calendar_config(CalendarConfig {
            epoch_tick: Tick(1),
            start_year: 2200,
            start_month: 1,
            start_day: 1,
            start_hour: 0,
            ticks_per_hour: 1,
            hours_per_day: 24,
            days_per_month: vec![30; 12],
        }).expect("valid campaign calendar");

        let insight_stat = StatId::new("anomaly_insight").expect("valid stat ID");
        simulation.state_mut().set_base_stat(EMPIRE_ENTITY, insight_stat, Fixed::ZERO);

        let mut initial_commands = Vec::new();
        let mut sequence = 0_u64;
        let mut push = |action| {
            initial_commands.push(QueuedCommand::new(Tick(1), PlayerId(0), sequence, action));
            sequence += 1;
        };
        push(CommandAction::AddCountry {
            country_id: EMPIRE_ID,
            tag: CountryTag::new("HUM").expect("valid player tag"),
        });
        push(CommandAction::AddCountry {
            country_id: RIVAL_ID,
            tag: CountryTag::new("HLC").expect("valid rival tag"),
        });
        for system in &systems {
            let owner = match system.id {
                1 | 5 => Some(EMPIRE_ID),
                3 | 8 => Some(RIVAL_ID),
                _ => None,
            };
            push(CommandAction::AddProvince {
                province_id: ProvinceId(system.id),
                owner,
            });
        }
        for (entity, tag, name) in [
            (EMPIRE_ENTITY, "empire", "United Terran Republic"),
            (RIVAL_ENTITY, "empire", "Helios Compact"),
        ] {
            push(CommandAction::CreateEntity { entity_id: entity });
            push(CommandAction::AddEntityTag { entity_id: entity, tag: tag.to_owned() });
            push(CommandAction::SetComponentField {
                entity_id: entity,
                component: "identity".to_owned(),
                field: "name".to_owned(),
                value: ComponentValue::Text(name.to_owned()),
            });
            push(CommandAction::SetComponentField {
                entity_id: entity,
                component: "government".to_owned(),
                field: "is_ai_controlled".to_owned(),
                value: ComponentValue::Boolean(entity == RIVAL_ENTITY),
            });
        }
        for (field, value) in [
            ("turns", ComponentValue::Integer(0)),
            ("last_action", ComponentValue::Text("Establishing frontier priorities".to_owned())),
            ("last_tick", ComponentValue::Integer(1)),
            ("last_score", ComponentValue::Integer(0)),
            ("policy", ComponentValue::Text("Adaptive".to_owned())),
            ("research_bonus", ComponentValue::Integer(0)),
            ("industry_count", ComponentValue::Integer(0)),
            ("colony_population", ComponentValue::Integer(0)),
        ] {
            push(CommandAction::SetComponentField {
                entity_id: RIVAL_ENTITY,
                component: "ai_directive".to_owned(),
                field: field.to_owned(),
                value,
            });
        }
        push(CommandAction::CreateEntity { entity_id: GALAXY_META_ENTITY });
        push(CommandAction::AddEntityTag {
            entity_id: GALAXY_META_ENTITY,
            tag: "campaign_meta".to_owned(),
        });
        push(CommandAction::SetComponentField {
            entity_id: GALAXY_META_ENTITY,
            component: "campaign".to_owned(),
            field: "galaxy_seed".to_owned(),
            value: ComponentValue::Integer(galaxy_seed as i64),
        });
        simulation.schedule_commands(initial_commands).expect("valid initial commands");
        simulation.step().expect("initial campaign tick");

        let energy = ResourceId::new("energy").expect("resource ID");
        let minerals = ResourceId::new("minerals").expect("resource ID");
        let food = ResourceId::new("food").expect("resource ID");
        let alloys = ResourceId::new("alloys").expect("resource ID");
        let mut gameplay = GameplayState::default();
        for module in [
            GameplayModule::Economy,
            GameplayModule::Population,
            GameplayModule::Research,
            GameplayModule::Diplomacy,
            GameplayModule::Military,
            GameplayModule::Missions,
        ] {
            gameplay.enable(module);
        }

        gameplay.economy.set_stock(EMPIRE_ENTITY, energy.clone(), 150).expect("initial energy");
        gameplay.economy.set_stock(EMPIRE_ENTITY, minerals.clone(), 100).expect("initial minerals");
        gameplay.economy.set_stock(EMPIRE_ENTITY, food.clone(), 120).expect("initial food");
        gameplay.economy.set_stock(EMPIRE_ENTITY, alloys.clone(), 18).expect("initial alloys");
        for system in systems.iter().filter(|system| matches!(system.id, 1 | 5)) {
            gameplay.economy.add_production_rule(ProductionRule {
                id: 100 + u64::from(system.id),
                owner: EMPIRE_ENTITY,
                max_cycles_per_tick: 1,
                inputs: BTreeMap::new(),
                outputs: BTreeMap::from([
                    (energy.clone(), u32::try_from(system.energy).expect("positive system energy")),
                    (minerals.clone(), u32::try_from(system.minerals).expect("positive system minerals")),
                    (food.clone(), 8),
                ]),
            }).expect("valid home-system production rule");
        }
        gameplay.economy.add_production_rule(ProductionRule {
            id: 2,
            owner: EMPIRE_ENTITY,
            max_cycles_per_tick: 1,
            inputs: BTreeMap::from([(energy.clone(), 3), (minerals.clone(), 2)]),
            outputs: BTreeMap::from([(alloys.clone(), 1)]),
        }).expect("valid alloy production rule");
        gameplay.economy.add_population(PopulationGroup {
            id: EntityId(101),
            inventory_owner: EMPIRE_ENTITY,
            location: moltke_core::NodeId(1),
            size: 8_400,
            needs_per_1000: BTreeMap::from([(food.clone(), 1)]),
            ideology_bp: BTreeMap::from([("materialist".to_owned(), 5_500), ("scientist".to_owned(), 4_500)]),
        }).expect("valid population group");
        gameplay.economy.add_population(PopulationGroup {
            id: EntityId(102),
            inventory_owner: EMPIRE_ENTITY,
            location: moltke_core::NodeId(5),
            size: 2_100,
            needs_per_1000: BTreeMap::from([(food.clone(), 1)]),
            ideology_bp: BTreeMap::from([("materialist".to_owned(), 3_000), ("scientist".to_owned(), 7_000)]),
        }).expect("valid frontier population group");

        gameplay.economy.set_stock(RIVAL_ENTITY, energy.clone(), 100).expect("rival initial energy");
        gameplay.economy.set_stock(RIVAL_ENTITY, minerals.clone(), 105).expect("rival initial minerals");
        gameplay.economy.set_stock(RIVAL_ENTITY, food.clone(), 120).expect("rival initial food");
        gameplay.economy.set_stock(RIVAL_ENTITY, alloys.clone(), 14).expect("rival initial alloys");
        for system in systems.iter().filter(|system| matches!(system.id, 3 | 8)) {
            gameplay.economy.add_production_rule(ProductionRule {
                id: 200 + u64::from(system.id),
                owner: RIVAL_ENTITY,
                max_cycles_per_tick: 1,
                inputs: BTreeMap::new(),
                outputs: BTreeMap::from([
                    (energy.clone(), u32::try_from(system.energy).expect("positive rival energy")),
                    (minerals.clone(), u32::try_from(system.minerals).expect("positive rival minerals")),
                    (food.clone(), 8),
                ]),
            }).expect("valid rival home-system production rule");
        }
        gameplay.economy.add_population(PopulationGroup {
            id: EntityId(203),
            inventory_owner: RIVAL_ENTITY,
            location: moltke_core::NodeId(3),
            size: 5_200,
            needs_per_1000: BTreeMap::from([(food.clone(), 1)]),
            ideology_bp: BTreeMap::from([("industrialist".to_owned(), 5_500), ("scientist".to_owned(), 4_500)]),
        }).expect("valid rival core population");
        gameplay.economy.add_population(PopulationGroup {
            id: EntityId(208),
            inventory_owner: RIVAL_ENTITY,
            location: moltke_core::NodeId(8),
            size: 3_800,
            needs_per_1000: BTreeMap::from([(food.clone(), 1)]),
            ideology_bp: BTreeMap::from([("industrialist".to_owned(), 3_500), ("scientist".to_owned(), 6_500)]),
        }).expect("valid rival frontier population");

        gameplay.research.add_technology(Technology {
            id: "helios_phase_array".to_owned(),
            owner: RIVAL_ENTITY,
            prerequisites: BTreeSet::new(),
            progress: 0,
            required_progress: 70,
        }).expect("valid rival starter technology");
        gameplay.research.add_technology(Technology {
            id: "helios_fabrication".to_owned(),
            owner: RIVAL_ENTITY,
            prerequisites: BTreeSet::from(["helios_phase_array".to_owned()]),
            progress: 0,
            required_progress: 120,
        }).expect("valid rival advanced technology");
        gameplay.research.set_research_points(RIVAL_ENTITY, 5);

        gameplay.military.add_stack(UnitStack {
            id: UnitStackId(2),
            owner: RIVAL_ENTITY,
            location: moltke_core::NodeId(3),
            strength: 10,
            supply: 45,
            movement_per_tick: 1,
        }, simulation.state().map_graph()).expect("valid rival patrol fleet");

        gameplay.research.add_technology(Technology {
            id: "stellar_cartography".to_owned(),
            owner: EMPIRE_ENTITY,
            prerequisites: BTreeSet::new(),
            progress: 0,
            required_progress: 60,
        }).expect("valid starter technology");
        gameplay.research.add_technology(Technology {
            id: "quantum_drives".to_owned(),
            owner: EMPIRE_ENTITY,
            prerequisites: BTreeSet::from(["stellar_cartography".to_owned()]),
            progress: 0,
            required_progress: 100,
        }).expect("valid advanced technology");
        gameplay.research.set_research_points(EMPIRE_ENTITY, 2);

        gameplay.missions.add_mission(Mission {
            id: "survey_the_frontier".to_owned(),
            owner: EMPIRE_ENTITY,
            progress: 0,
            required_progress: 50,
            expires_at: None,
        }).expect("valid exploration mission");
        gameplay.missions.set_progress_per_tick(EMPIRE_ENTITY, 1);

        gameplay.diplomacy.set_relation(EMPIRE_ENTITY, RIVAL_ENTITY, 2_500).expect("valid relations");
        gameplay.diplomacy.add_treaty(Treaty {
            id: 1,
            kind: "research_pact".to_owned(),
            parties: BTreeSet::from([EMPIRE_ENTITY, RIVAL_ENTITY]),
            signed_at: Tick(1),
            expires_at: Some(Tick(300)),
        }).expect("valid research pact");

        gameplay.military.add_stack(UnitStack {
            id: SCOUT_ID,
            owner: EMPIRE_ENTITY,
            location: moltke_core::NodeId(1),
            strength: 8,
            supply: 40,
            movement_per_tick: 1,
        }, simulation.state().map_graph()).expect("valid science ship");

        let campaign = Campaign::new(simulation, gameplay);
        let mut event_catalog = EventCatalog::default();
        let event_stat = StatId::new("anomaly_insight").expect("valid stat ID");
        event_catalog.insert(EventDefinition {
            id: EventId::new("the_nyx_signal").expect("valid event ID"),
            recipient: PLAYER,
            trigger: TriggerExpr::TickAtLeast(Tick(18)),
            once: true,
            cooldown_ticks: None,
            mean_time_to_happen_ticks: None,
            options: vec![
                EventOption {
                    id: "decode".to_owned(),
                    localization_key: "event.nyx_signal.decode".to_owned(),
                    effects: vec![CommandAction::SetStat {
                        entity: EMPIRE_ENTITY,
                        stat: event_stat.clone(),
                        value: Fixed::from_raw(30_000),
                    }],
                },
                EventOption {
                    id: "quarantine".to_owned(),
                    localization_key: "event.nyx_signal.quarantine".to_owned(),
                    effects: vec![CommandAction::SetStat {
                        entity: EMPIRE_ENTITY,
                        stat: event_stat,
                        value: Fixed::from_raw(5_000),
                    }],
                },
            ],
        }).expect("valid event catalog");

        let mut game = Self {
            campaign,
            event_engine: EventEngine,
            event_catalog,
            clock: FixedStepClock::new(2).expect("positive tick rate"),
            last_frame: Instant::now(),
            systems,
            selected_system: 2,
            screen: Screen::Galaxy,
            galaxy_mode: GalaxyMode::Political,
            resource_ids: [energy, minerals, food, alloys],
            research_progress: BTreeMap::new(),
            mission_progress: 0,
            mission_completed: false,
            sequence: 100,
            save_path: SAVE_FILE.to_owned(),
            message: "Welcome, Commander. The frontier is open. Survey the Nyx signal and secure the Kepler corridor.".to_owned(),
            last_hash: String::new(),
            galaxy_seed,
            engine_probe_results: Vec::new(),
        };
        game.refresh_hash();
        game
    }

    fn resource_stock(&self, index: usize) -> i64 {
        self.campaign.gameplay().economy.stock(EMPIRE_ENTITY, &self.resource_ids[index])
    }

    fn owner(&self, system_id: u32) -> Option<CountryId> {
        self.campaign.simulation().state().province(ProvinceId(system_id)).and_then(|province| province.owner)
    }

    fn system(&self, id: u32) -> &StarSystem {
        self.systems.iter().find(|system| system.id == id).expect("system IDs are contiguous and complete")
    }

    fn selected_system(&self) -> &StarSystem {
        self.system(self.selected_system)
    }

    fn empire_system_count(&self) -> usize {
        self.systems.iter().filter(|system| self.owner(system.id) == Some(EMPIRE_ID)).count()
    }

    fn empire_population(&self) -> u64 {
        self.systems.iter()
            .filter(|system| self.owner(system.id) == Some(EMPIRE_ID))
            .map(|system| system.population)
            .sum()
    }

    fn rival_stock(&self, index: usize) -> i64 {
        self.campaign.gameplay().economy.stock(RIVAL_ENTITY, &self.resource_ids[index])
    }

    fn rival_system_count(&self) -> usize {
        self.systems.iter().filter(|system| self.owner(system.id) == Some(RIVAL_ID)).count()
    }

    fn rival_population(&self) -> u64 {
        let homeworld_population = self.systems.iter()
            .filter(|system| self.owner(system.id) == Some(RIVAL_ID))
            .map(|system| system.population)
            .sum::<u64>();
        homeworld_population.saturating_add(self.rival_ai_int("colony_population").max(0) as u64)
    }

    fn player_fleet_count(&self) -> usize {
        self.campaign.gameplay().military.stacks().values()
            .filter(|stack| stack.owner == EMPIRE_ENTITY)
            .count()
    }

    fn rival_fleet_count(&self) -> usize {
        self.campaign.gameplay().military.stacks().values()
            .filter(|stack| stack.owner == RIVAL_ENTITY)
            .count()
    }

    fn rival_ai_int(&self, field: &str) -> i64 {
        self.campaign.simulation().state().entities().get(RIVAL_ENTITY)
            .and_then(|entity| entity.components.get("ai_directive"))
            .and_then(|fields| fields.get(field))
            .and_then(|value| match value {
                ComponentValue::Integer(number) => Some(*number),
                _ => None,
            })
            .unwrap_or(0)
    }

    fn rival_ai_text(&self, field: &str) -> String {
        self.campaign.simulation().state().entities().get(RIVAL_ENTITY)
            .and_then(|entity| entity.components.get("ai_directive"))
            .and_then(|fields| fields.get(field))
            .and_then(|value| match value {
                ComponentValue::Text(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "Unavailable".to_owned())
    }

    fn rival_ai_turns(&self) -> u64 {
        self.rival_ai_int("turns").max(0) as u64
    }

    fn can_empire_colonize(&self, country_id: CountryId, inventory_owner: EntityId, system_id: u32) -> bool {
        if self.owner(system_id).is_some()
            || self.campaign.gameplay().economy.stock(inventory_owner, &self.resource_ids[0]) < 10
            || self.campaign.gameplay().economy.stock(inventory_owner, &self.resource_ids[1]) < 15
        {
            return false;
        }
        self.campaign.simulation().state().map_graph().edges().values().any(|edge| {
            edge.to.0 == system_id && self.owner(edge.from.0) == Some(country_id)
        })
    }

    fn can_colonize(&self, system_id: u32) -> bool {
        if self.owner(system_id).is_some() || self.resource_stock(0) < 10 || self.resource_stock(1) < 15 {
            return false;
        }
        let graph = self.campaign.simulation().state().map_graph();
        graph.edges().values().any(|edge| {
            edge.to.0 == system_id && self.owner(edge.from.0) == Some(EMPIRE_ID)
        })
    }

    fn colonize_selected(&mut self) {
        let target = self.selected_system;
        if !self.can_colonize(target) {
            self.message = "Colonization unavailable: choose an unclaimed neighboring system and check your reserves.".to_owned();
            return;
        }
        let current_tick = self.campaign.simulation().state().tick().0;
        let Some(next_tick) = current_tick.checked_add(1) else {
            self.message = "The simulation tick counter reached its limit.".to_owned();
            return;
        };
        let command = QueuedCommand::new(
            Tick(next_tick),
            PLAYER,
            self.sequence,
            CommandAction::TransferProvince { province_id: ProvinceId(target), new_owner: Some(EMPIRE_ID) },
        );
        match self.campaign.simulation_mut().schedule_command(command) {
            Ok(()) => {
                self.sequence += 1;
                let energy = self.resource_stock(0) - 10;
                let minerals = self.resource_stock(1) - 15;
                let new_colony = self.system(target).clone();
                let economy = &mut self.campaign.gameplay_mut().economy;
                economy.set_stock(EMPIRE_ENTITY, self.resource_ids[0].clone(), energy).expect("non-negative energy");
                economy.set_stock(EMPIRE_ENTITY, self.resource_ids[1].clone(), minerals).expect("non-negative minerals");
                let rule = ProductionRule {
                    id: 100 + u64::from(target),
                    owner: EMPIRE_ENTITY,
                    max_cycles_per_tick: 1,
                    inputs: BTreeMap::new(),
                    outputs: BTreeMap::from([
                        (self.resource_ids[0].clone(), u32::try_from(new_colony.energy).expect("positive system energy")),
                        (self.resource_ids[1].clone(), u32::try_from(new_colony.minerals).expect("positive system minerals")),
                        (self.resource_ids[2].clone(), 4),
                    ]),
                };
                if let Err(error) = economy.add_production_rule(rule) {
                    self.message = format!("Colony command queued, but production rule failed: {error:?}");
                    return;
                }
                self.message = format!("Colony charter approved for {}. New production begins on the next campaign tick.", new_colony.name);
            }
            Err(error) => self.message = format!("Command rejected by Moltke: {error:?}"),
        }
    }

    fn commission_player_fleet(&mut self) {
        if self.resource_stock(0) < 10 || self.resource_stock(3) < 8 {
            self.message = "Fleet construction requires 10 energy and 8 alloys.".to_owned();
            return;
        }
        let home_system = self.systems.iter()
            .find(|system| self.owner(system.id) == Some(EMPIRE_ID))
            .map(|system| system.id)
            .unwrap_or(1);
        let graph = self.campaign.simulation().state().map_graph().clone();
        let next_id = self.campaign.gameplay().military.stacks().keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(1)
            .saturating_add(1);
        let energy_stock = self.resource_stock(0) - 10;
        let alloy_stock = self.resource_stock(3) - 8;
        {
            let resources = self.resource_ids.clone();
            let economy = &mut self.campaign.gameplay_mut().economy;
            economy.set_stock(EMPIRE_ENTITY, resources[0].clone(), energy_stock).expect("fleet energy reserve");
            economy.set_stock(EMPIRE_ENTITY, resources[3].clone(), alloy_stock).expect("fleet alloy reserve");
        }
        match self.campaign.gameplay_mut().military.add_stack(UnitStack {
            id: UnitStackId(next_id),
            owner: EMPIRE_ENTITY,
            location: moltke_core::NodeId(home_system),
            strength: 10,
            supply: 45,
            movement_per_tick: 1,
        }, &graph) {
            Ok(()) => self.message = format!("New patrol fleet commissioned at {}.", self.system(home_system).name),
            Err(error) => self.message = format!("Fleet construction failed: {error:?}"),
        }
    }

    fn send_scout(&mut self) {
        let target = self.selected_system;
        let graph = self.campaign.simulation().state().map_graph().clone();
        let Some(stack) = self.campaign.gameplay().military.stacks().get(&SCOUT_ID) else {
            self.message = "Science ship not found in the military state.".to_owned();
            return;
        };
        if stack.location.0 == target {
            self.message = "The science ship is already in this system.".to_owned();
            return;
        }
        let Some(path) = graph.shortest_path(stack.location, moltke_core::NodeId(target), &BTreeMap::new()).ok().flatten() else {
            self.message = "No valid hyperlane route reaches this system.".to_owned();
            return;
        };
        let route_length = path.edges.len();
        match self.campaign.gameplay_mut().military.order_movement(SCOUT_ID, path, &graph) {
            Ok(()) => self.message = format!("Science ship route plotted: {route_length} hyperlane(s) to {}. Movement resolves on campaign ticks.", self.system(target).name),
            Err(error) => self.message = format!("Route order rejected: {error:?}"),
        }
    }

    fn advance_rival_ai(&mut self, next_tick: u64) {
        if !next_tick.is_multiple_of(3) {
            return;
        }

        let mut candidates = Vec::new();
        let directive = |intent: &str| CommandAction::SetComponentField {
            entity_id: RIVAL_ENTITY,
            component: "ai_directive".to_owned(),
            field: "pending_intent".to_owned(),
            value: ComponentValue::Text(intent.to_owned()),
        };

        for system in &self.systems {
            if self.can_empire_colonize(RIVAL_ID, RIVAL_ENTITY, system.id) {
                candidates.push(UtilityCandidate {
                    actor_id: RIVAL_ENTITY,
                    action_id: format!("colonize_{}", system.id),
                    base_score: Fixed::from_raw(0),
                    features: BTreeMap::from([
                        ("expansion".to_owned(), Fixed::from_raw(10_000)),
                        ("economy".to_owned(), Fixed::from_raw(system.energy * 450 + system.minerals * 550)),
                        ("science".to_owned(), Fixed::from_raw(system.science * 1_000)),
                        ("security".to_owned(), Fixed::from_raw(0)),
                        ("diplomacy".to_owned(), Fixed::from_raw(0)),
                    ]),
                    command: CommandAction::TransferProvince {
                        province_id: ProvinceId(system.id),
                        new_owner: Some(RIVAL_ID),
                    },
                });
            }
        }

        if self.rival_ai_int("industry_count") < 4
            && self.rival_stock(0) >= 24
            && self.rival_stock(1) >= 28
        {
            candidates.push(UtilityCandidate {
                actor_id: RIVAL_ENTITY,
                action_id: "build_industry".to_owned(),
                base_score: Fixed::from_raw(700),
                features: BTreeMap::from([
                    ("expansion".to_owned(), Fixed::from_raw(0)),
                    ("economy".to_owned(), Fixed::from_raw(10_000)),
                    ("science".to_owned(), Fixed::from_raw(0)),
                    ("security".to_owned(), Fixed::from_raw(500)),
                    ("diplomacy".to_owned(), Fixed::from_raw(0)),
                ]),
                command: directive("industrialize"),
            });
        }

        if (!self.campaign.gameplay().research.complete(RIVAL_ENTITY, "helios_phase_array")
            || !self.campaign.gameplay().research.complete(RIVAL_ENTITY, "helios_fabrication"))
            && self.rival_ai_int("research_bonus") < 8
        {
            candidates.push(UtilityCandidate {
                actor_id: RIVAL_ENTITY,
                action_id: "research_focus".to_owned(),
                base_score: Fixed::from_raw(800),
                features: BTreeMap::from([
                    ("expansion".to_owned(), Fixed::from_raw(0)),
                    ("economy".to_owned(), Fixed::from_raw(0)),
                    ("science".to_owned(), Fixed::from_raw(10_000)),
                    ("security".to_owned(), Fixed::from_raw(0)),
                    ("diplomacy".to_owned(), Fixed::from_raw(0)),
                ]),
                command: directive("scientific_focus"),
            });
        }

        if self.rival_fleet_count() < 3 && self.rival_stock(3) >= 8 && self.rival_stock(0) >= 10 {
            candidates.push(UtilityCandidate {
                actor_id: RIVAL_ENTITY,
                action_id: "commission_fleet".to_owned(),
                base_score: Fixed::from_raw(600),
                features: BTreeMap::from([
                    ("expansion".to_owned(), Fixed::from_raw(2_000)),
                    ("economy".to_owned(), Fixed::from_raw(0)),
                    ("science".to_owned(), Fixed::from_raw(0)),
                    ("security".to_owned(), Fixed::from_raw(10_000)),
                    ("diplomacy".to_owned(), Fixed::from_raw(0)),
                ]),
                command: directive("fleet_readiness"),
            });
        }

        let relation = self.campaign.gameplay().diplomacy.relation(EMPIRE_ENTITY, RIVAL_ENTITY);
        if relation < 8_000 {
            candidates.push(UtilityCandidate {
                actor_id: RIVAL_ENTITY,
                action_id: "diplomatic_outreach".to_owned(),
                base_score: Fixed::from_raw(900),
                features: BTreeMap::from([
                    ("expansion".to_owned(), Fixed::from_raw(0)),
                    ("economy".to_owned(), Fixed::from_raw(0)),
                    ("science".to_owned(), Fixed::from_raw(0)),
                    ("security".to_owned(), Fixed::from_raw(0)),
                    ("diplomacy".to_owned(), Fixed::from_raw(10_000)),
                ]),
                command: directive("diplomatic_outreach"),
            });
        }

        let weights = UtilityWeights {
            by_feature: BTreeMap::from([
                ("expansion".to_owned(), Fixed::from_raw(6_500)),
                ("economy".to_owned(), Fixed::from_raw(4_200)),
                ("science".to_owned(), Fixed::from_raw(4_000)),
                ("security".to_owned(), Fixed::from_raw(4_200)),
                ("diplomacy".to_owned(), Fixed::from_raw(4_500)),
            ]),
        };
        let Ok(ranked) = rank_candidates(&candidates, &weights, 2) else {
            return;
        };
        let Some(best) = ranked.first() else {
            return;
        };

        let action_id = best.action_id.clone();
        let score = best.score.raw();
        let mut next_research_bonus = self.rival_ai_int("research_bonus").max(0);
        let mut next_industry_count = self.rival_ai_int("industry_count").max(0);
        let mut next_colony_population = self.rival_ai_int("colony_population").max(0);
        let mut queued = Vec::new();

        let (last_action, policy) = if let Some(target_text) = action_id.strip_prefix("colonize_") {
            let Ok(target) = target_text.parse::<u32>() else { return; };
            if !self.can_empire_colonize(RIVAL_ID, RIVAL_ENTITY, target) {
                return;
            }
            next_colony_population = next_colony_population.saturating_add(1_200);
            (
                format!("Chartered a colony in {}", self.system(target).name),
                "Expansionist",
            )
        } else {
            match action_id.as_str() {
                "build_industry" => {
                    next_industry_count = next_industry_count.saturating_add(1);
                    (
                        "Commissioned a new industrial production line".to_owned(),
                        "Industrialist",
                    )
                }
                "research_focus" => {
                    next_research_bonus = (next_research_bonus + 2).min(8);
                    (
                        "Redirected resources toward advanced research".to_owned(),
                        "Scientific",
                    )
                }
                "commission_fleet" => (
                    "Commissioned a new patrol fleet".to_owned(),
                    "Militarist",
                ),
                "diplomatic_outreach" => (
                    "Opened a new diplomatic channel with the Republic".to_owned(),
                    "Diplomatic",
                ),
                _ => return,
            }
        };

        // Commit the actual top-ranked command, not just its diagnostic action ID.
        queued.push(best.command.clone());

        let next_turns = self.rival_ai_turns().saturating_add(1);
        for (field, value) in [
            ("turns", ComponentValue::Integer(next_turns.min(i64::MAX as u64) as i64)),
            ("last_action", ComponentValue::Text(last_action.clone())),
            ("last_tick", ComponentValue::Integer(next_tick.min(i64::MAX as u64) as i64)),
            ("last_score", ComponentValue::Integer(score)),
            ("policy", ComponentValue::Text(policy.to_owned())),
            ("research_bonus", ComponentValue::Integer(next_research_bonus)),
            ("industry_count", ComponentValue::Integer(next_industry_count)),
            ("colony_population", ComponentValue::Integer(next_colony_population)),
        ] {
            queued.push(CommandAction::SetComponentField {
                entity_id: RIVAL_ENTITY,
                component: "ai_directive".to_owned(),
                field: field.to_owned(),
                value,
            });
        }

        let mut sequence = self.sequence;
        let commands = queued.into_iter().map(|action| {
            let command = QueuedCommand::new(Tick(next_tick), RIVAL_PLAYER, sequence, action);
            sequence = sequence.saturating_add(1);
            command
        }).collect::<Vec<_>>();
        if let Err(error) = self.campaign.simulation_mut().schedule_commands(commands) {
            self.message = format!("Helios Compact command rejected: {error:?}");
            return;
        }
        self.sequence = sequence;

        match action_id.as_str() {
            action if action.starts_with("colonize_") => {
                let target = action.trim_start_matches("colonize_").parse::<u32>().expect("validated target");
                let colony = self.system(target).clone();
                let energy_stock = self.rival_stock(0) - 10;
                let mineral_stock = self.rival_stock(1) - 15;
                let resources = self.resource_ids.clone();
                {
                    let economy = &mut self.campaign.gameplay_mut().economy;
                    economy.set_stock(RIVAL_ENTITY, resources[0].clone(), energy_stock).expect("affordable rival colony");
                    economy.set_stock(RIVAL_ENTITY, resources[1].clone(), mineral_stock).expect("affordable rival colony");
                    economy.add_production_rule(ProductionRule {
                        id: 300 + u64::from(target),
                        owner: RIVAL_ENTITY,
                        max_cycles_per_tick: 1,
                        inputs: BTreeMap::new(),
                        outputs: BTreeMap::from([
                            (resources[0].clone(), u32::try_from(colony.energy).expect("positive colony energy")),
                            (resources[1].clone(), u32::try_from(colony.minerals).expect("positive colony minerals")),
                            (resources[2].clone(), 4),
                        ]),
                    }).expect("unique rival colony production rule");
                    economy.add_population(PopulationGroup {
                        id: EntityId(2_000 + u64::from(target)),
                        inventory_owner: RIVAL_ENTITY,
                        location: moltke_core::NodeId(target),
                        size: 1_200,
                        needs_per_1000: BTreeMap::from([(resources[2].clone(), 1)]),
                        ideology_bp: BTreeMap::from([("industrialist".to_owned(), 4_000), ("scientist".to_owned(), 6_000)]),
                    }).expect("unique rival colony population");
                }
            }
            "build_industry" => {
                let resources = self.resource_ids.clone();
                let energy_stock = self.rival_stock(0) - 12;
                let mineral_stock = self.rival_stock(1) - 12;
                let economy = &mut self.campaign.gameplay_mut().economy;
                economy.set_stock(RIVAL_ENTITY, resources[0].clone(), energy_stock).expect("industry energy reserve");
                economy.set_stock(RIVAL_ENTITY, resources[1].clone(), mineral_stock).expect("industry mineral reserve");
                economy.add_production_rule(ProductionRule {
                    id: 5_000 + next_tick,
                    owner: RIVAL_ENTITY,
                    max_cycles_per_tick: 1,
                    inputs: BTreeMap::from([(resources[0].clone(), 3), (resources[1].clone(), 1)]),
                    outputs: BTreeMap::from([(resources[1].clone(), 2), (resources[3].clone(), 1)]),
                }).expect("unique rival industrial production rule");
            }
            "research_focus" => {}
            "commission_fleet" => {
                let resources = self.resource_ids.clone();
                let energy_stock = self.rival_stock(0) - 10;
                let alloy_stock = self.rival_stock(3) - 8;
                let home_system = self.systems.iter()
                    .find(|system| self.owner(system.id) == Some(RIVAL_ID))
                    .map(|system| system.id)
                    .unwrap_or(3);
                let graph = self.campaign.simulation().state().map_graph().clone();
                {
                    let economy = &mut self.campaign.gameplay_mut().economy;
                    economy.set_stock(RIVAL_ENTITY, resources[0].clone(), energy_stock).expect("fleet energy reserve");
                    economy.set_stock(RIVAL_ENTITY, resources[3].clone(), alloy_stock).expect("fleet alloy reserve");
                }
                self.campaign.gameplay_mut().military.add_stack(UnitStack {
                    id: UnitStackId(1_000 + next_tick),
                    owner: RIVAL_ENTITY,
                    location: moltke_core::NodeId(home_system),
                    strength: 9,
                    supply: 40,
                    movement_per_tick: 1,
                }, &graph).expect("unique rival fleet");
            }
            "diplomatic_outreach" => {
                let current = self.campaign.gameplay().diplomacy.relation(EMPIRE_ENTITY, RIVAL_ENTITY);
                let improved = current.saturating_add(600).min(8_500);
                self.campaign.gameplay_mut().diplomacy
                    .set_relation(EMPIRE_ENTITY, RIVAL_ENTITY, improved)
                    .expect("valid bilateral relations");
            }
            _ => {}
        }
    }

    fn advance_tick(&mut self) {
        let next_tick = self.campaign.simulation().state().tick().0.saturating_add(1);
        self.advance_rival_ai(next_tick);

        let rival_research_bonus = self.rival_ai_int("research_bonus").max(0) as u64;
        let rival_research_points = self.systems.iter()
            .filter(|system| self.owner(system.id) == Some(RIVAL_ID))
            .map(|system| system.science.max(0) as u64)
            .sum::<u64>()
            .saturating_add(rival_research_bonus);
        self.campaign.gameplay_mut().research.set_research_points(RIVAL_ENTITY, rival_research_points);

        let research_points = self.systems.iter()
            .filter(|system| self.owner(system.id) == Some(EMPIRE_ID))
            .map(|system| system.science.max(0) as u64)
            .sum::<u64>();
        self.campaign.gameplay_mut().research.set_research_points(EMPIRE_ENTITY, research_points);
        match self.campaign.advance_tick(&self.event_engine, &self.event_catalog, &BTreeMap::new()) {
            Ok(report) => {
                for result in report.gameplay.research {
                    self.research_progress.insert(result.technology_id.clone(), result.progress);
                    if result.completed {
                        self.message = format!("Research completed: {}.", result.technology_id.replace('_', " "));
                    }
                }
                for result in report.gameplay.missions {
                    if result.mission_id == "survey_the_frontier" {
                        self.mission_progress = result.progress;
                        self.mission_completed = result.completed;
                    }
                }
                if !report.gameplay.movement.is_empty() {
                    let location = report.gameplay.movement.last().expect("non-empty movement").location.0;
                    self.message = format!("Science ship arrived at {}.", self.system(location).name);
                }
                if !report.event_commands.is_empty() {
                    self.message = "An unknown signal has entered the event queue. Review the anomaly briefing.".to_owned();
                }
            }
            Err(error) => self.message = format!("Campaign tick failed: {error:?}"),
        }
        self.refresh_hash();
    }

    fn choose_event(&mut self, option_id: &str) {
        let pending = self.campaign.simulation().state().event_runtime().pending().values().next().cloned();
        let Some(pending) = pending else { return; };
        match self.event_engine.choose(
            self.campaign.simulation_mut(),
            &self.event_catalog,
            pending.instance_id,
            PLAYER,
            option_id,
            self.sequence,
        ) {
            Ok(commands) => {
                self.sequence = self.sequence.saturating_add(commands.len() as u64);
                self.message = if option_id == "decode" {
                    "The signal is decoded. Its data has been committed to the empire's research archive.".to_owned()
                } else {
                    "The signal is quarantined. The science division will proceed cautiously.".to_owned()
                };
            }
            Err(error) => self.message = format!("Event choice rejected: {error:?}"),
        }
    }

    fn save_campaign(&mut self) {
        match self.campaign.to_save_json() {
            Ok(json) => match std::fs::write(&self.save_path, json) {
                Ok(()) => self.message = format!("Campaign saved to {}.", self.save_path),
                Err(error) => self.message = format!("Save failed: {error}"),
            },
            Err(error) => self.message = format!("Campaign serialization failed: {error:?}"),
        }
    }

    fn load_campaign(&mut self) {
        match std::fs::read_to_string(&self.save_path) {
            Ok(json) => match Campaign::from_save_json(&json) {
                Ok(campaign) => {
                    self.campaign = campaign;
                    self.sequence = self.campaign.simulation().queued_commands()
                        .iter()
                        .filter(|command| command.player_id == PLAYER)
                        .map(|command| command.sequence)
                        .max()
                        .unwrap_or(99)
                        .saturating_add(1)
                        .max(100);
                    let saved_seed = self.campaign.simulation().state().entities()
                        .get(GALAXY_META_ENTITY)
                        .and_then(|entity| entity.components.get("campaign"))
                        .and_then(|fields| fields.get("galaxy_seed"))
                        .and_then(|value| match value {
                            ComponentValue::Integer(seed) => u64::try_from(*seed).ok(),
                            _ => None,
                        });
                    if let Some(seed) = saved_seed {
                        self.galaxy_seed = seed;
                        let (systems, _) = generate_galaxy(seed);
                        self.systems = systems;
                    }
                    self.research_progress.clear();
                    if let Some(mission) = self.campaign.gameplay().missions.missions().get("survey_the_frontier") {
                        self.mission_progress = mission.progress;
                        self.mission_completed = mission.progress >= mission.required_progress;
                    }
                    self.refresh_hash();
                    self.message = format!("Campaign loaded from {}.", self.save_path);
                }
                Err(error) => self.message = format!("Invalid campaign save: {error:?}"),
            },
            Err(error) => self.message = format!("Could not read save file: {error}"),
        }
    }

    fn refresh_hash(&mut self) {
        self.last_hash = self.campaign.simulation().canonical_state_hash()
            .map(|hash| hash.to_string())
            .unwrap_or_else(|_| "unavailable".to_owned());
    }

    fn ai_recommendation(&self) -> Option<(String, i64)> {
        let candidates: Vec<_> = self.systems.iter()
            .filter(|system| self.can_colonize(system.id))
            .map(|system| UtilityCandidate {
                actor_id: EMPIRE_ENTITY,
                action_id: format!("colonize_{}", system.id),
                base_score: Fixed::ZERO,
                features: BTreeMap::from([
                    ("energy".to_owned(), Fixed::from_raw(system.energy * 10_000)),
                    ("minerals".to_owned(), Fixed::from_raw(system.minerals * 10_000)),
                    ("science".to_owned(), Fixed::from_raw(system.science * 10_000)),
                ]),
                command: CommandAction::TransferProvince {
                    province_id: ProvinceId(system.id),
                    new_owner: Some(EMPIRE_ID),
                },
            })
            .collect();
        let weights = UtilityWeights {
            by_feature: BTreeMap::from([
                ("energy".to_owned(), Fixed::from_raw(4_000)),
                ("minerals".to_owned(), Fixed::from_raw(5_000)),
                ("science".to_owned(), Fixed::from_raw(7_000)),
            ]),
        };
        let ranked = rank_candidates(&candidates, &weights, 2).ok()?;
        let best = ranked.first()?;
        let id = best.action_id.strip_prefix("colonize_")?.parse::<u32>().ok()?;
        Some((self.system(id).name.to_owned(), best.score.raw()))
    }

    fn current_snapshot(&self) -> Option<MapRenderSnapshot> {
        let mode = MapModeDefinition {
            id: MapModeId::new(self.galaxy_mode.key().to_owned()).ok()?,
            tag_priority: Vec::new(),
            styles: BTreeMap::new(),
            default_style: NodeStyle {
                fill_rgba: [46, 67, 91, 255],
                border_rgba: [150, 178, 205, 255],
            },
        };
        let mut snapshot = MapRenderSnapshot::build(
            self.campaign.simulation().state().map_graph(),
            &mode,
            self.campaign.simulation().state().tick(),
        ).ok()?;
        for node in &mut snapshot.nodes {
            let id = node.id.0;
            let color = match self.galaxy_mode {
                GalaxyMode::Political => match self.owner(id) {
                    Some(owner) if owner == EMPIRE_ID => [61, 164, 232, 255],
                    Some(_) => [224, 112, 90, 255],
                    None => [92, 113, 142, 255],
                },
                GalaxyMode::Resources => {
                    let system = self.system(id);
                    let value = (system.energy + system.minerals + system.science).clamp(0, 20) as u8;
                    [35 + value * 7, 86 + value * 5, 135 + value * 4, 255]
                }
                GalaxyMode::Exploration => match self.owner(id) {
                    Some(owner) if owner == EMPIRE_ID => [49, 157, 191, 255],
                    Some(_) => [126, 91, 115, 255],
                    None if id == 7 => [184, 145, 78, 255],
                    None => [65, 81, 102, 255],
                },
            };
            node.style.fill_rgba = color;
            node.style.border_rgba = if id == self.selected_system { [255, 224, 141, 255] } else { [171, 192, 213, 255] };
        }
        Some(snapshot)
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let mut regenerate_galaxy = false;
        egui::TopBottomPanel::top("command_deck").exact_height(66.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("STELLAR DOMINION").size(19.0).strong().color(Color32::from_rgb(125, 196, 255)));
                    ui.label(egui::RichText::new("A Moltke Engine v1 showcase").size(10.0).color(Color32::from_rgb(133, 153, 177)));
                });
                ui.separator();
                let date = self.campaign.simulation().calendar_date().ok();
                if let Some(date) = date {
                    ui.label(egui::RichText::new(format!("{:04}.{:02}.{:02}", date.year, date.month, date.day)).strong().color(Color32::WHITE));
                }
                ui.label(egui::RichText::new(format!("SEED {:08X}", self.galaxy_seed & 0xffff_ffff)).monospace().size(10.0).color(Color32::from_rgb(129, 158, 190)));
                if ui.button("New Galaxy").on_hover_text("Generate a new deterministic galaxy from the next seed").clicked() {
                    regenerate_galaxy = true;
                }
                ui.separator();
                self.resource_chip(ui, "ENERGY", self.resource_stock(0), Color32::from_rgb(246, 198, 93));
                self.resource_chip(ui, "MINERALS", self.resource_stock(1), Color32::from_rgb(117, 190, 224));
                self.resource_chip(ui, "FOOD", self.resource_stock(2), Color32::from_rgb(117, 202, 145));
                self.resource_chip(ui, "ALLOYS", self.resource_stock(3), Color32::from_rgb(190, 157, 223));
                ui.separator();
                let mut paused = self.clock.is_paused();
                let pause_label = if paused { "▶ Resume" } else { "Ⅱ Pause" };
                if ui.toggle_value(&mut paused, pause_label).changed() {
                    self.clock.set_paused(paused);
                }
                if ui.button("＋ Tick").clicked() { self.advance_tick(); }
                let mut speed = self.clock.tick_rate_hz();
                if ui.add(egui::Slider::new(&mut speed, 1..=12).show_value(false).text("Speed")).changed() {
                    let paused = self.clock.is_paused();
                    self.clock = FixedStepClock::new(speed).expect("positive speed");
                    self.clock.set_paused(paused);
                }
                if ui.button("Save").on_hover_text("Save campaign state to JSON").clicked() {
                    self.save_campaign();
                }
                if ui.button("Load").on_hover_text("Load campaign state from JSON").clicked() {
                    self.load_campaign();
                }
                ui.add_space(8.0);
            });
        });
        if regenerate_galaxy {
            let next_seed = self.galaxy_seed.wrapping_add(1) & i64::MAX as u64;
            *self = Self::new_with_seed(next_seed);
        }
    }

    fn resource_chip(&self, ui: &mut egui::Ui, name: &str, value: i64, color: Color32) {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(name).size(9.0).strong().color(color));
            ui.label(egui::RichText::new(value.to_string()).size(15.0).strong().color(Color32::WHITE));
        });
        ui.add_space(7.0);
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation").exact_width(204.0).resizable(false).show(ctx, |ui| {
            ui.add_space(12.0);
            ui.label(egui::RichText::new("COMMAND").size(10.0).strong().color(Color32::from_rgb(105, 154, 198)));
            for (screen, label) in [
                (Screen::Galaxy, "✦  Galaxy"),
                (Screen::Empire, "▦  Empire"),
                (Screen::Research, "⌬  Research"),
                (Screen::Diplomacy, "◎  Diplomacy"),
                (Screen::EngineLab, "⚙  Engine Lab"),
            ] {
                if ui.selectable_label(self.screen == screen, egui::RichText::new(label).size(14.0)).clicked() {
                    self.screen = screen;
                }
            }
            ui.add_space(10.0);
            ui.separator();
            ui.label(egui::RichText::new("STAR CHART").size(10.0).strong().color(Color32::from_rgb(105, 154, 198)));
            for system in self.systems.clone() {
                let owner = self.owner(system.id);
                let symbol = match owner {
                    Some(owner) if owner == EMPIRE_ID => "●",
                    Some(_) => "◆",
                    None => "○",
                };
                let color = match owner {
                    Some(owner) if owner == EMPIRE_ID => Color32::from_rgb(101, 190, 255),
                    Some(_) => Color32::from_rgb(239, 133, 109),
                    None => Color32::from_rgb(143, 160, 181),
                };
                let label = format!("{symbol}  {}", system.name);
                if ui.selectable_label(self.selected_system == system.id, egui::RichText::new(label).color(color).size(12.0)).clicked() {
                    self.selected_system = system.id;
                    self.screen = Screen::Galaxy;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.separator();
                ui.label(egui::RichText::new("DIRECTIVES").size(10.0).strong().color(Color32::from_rgb(105, 154, 198)));
                let progress = (self.mission_progress as f32 / 50.0).clamp(0.0, 1.0);
                ui.label(egui::RichText::new("Survey the frontier").size(11.0));
                ui.add(egui::ProgressBar::new(progress).text(format!("{}/50", self.mission_progress)));
                if self.mission_completed {
                    ui.label(egui::RichText::new("✓ Directive completed").size(10.0).color(Color32::from_rgb(117, 202, 145)));
                }
                ui.label(egui::RichText::new(format!("{} / 8 systems under your flag", self.empire_system_count())).size(10.0).color(Color32::GRAY));
            });
        });
    }

    fn galaxy_view(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("GALACTIC FRONTIER");
            ui.add_space(10.0);
            for mode in [GalaxyMode::Political, GalaxyMode::Resources, GalaxyMode::Exploration] {
                if ui.selectable_label(self.galaxy_mode == mode, mode.label()).clicked() {
                    self.galaxy_mode = mode;
                }
            }
        });
        ui.label(egui::RichText::new("Select a star system to inspect it, establish colonies, or chart a science-ship route.").color(Color32::from_rgb(145, 164, 189)).size(11.0));
        ui.add_space(6.0);
        let available = ui.available_size().max(Vec2::new(300.0, 300.0));
        let (rect, _) = ui.allocate_exact_size(available, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, Color32::from_rgb(5, 10, 23));
        for index in 0..90_u32 {
            let x = rect.left() + ((index.wrapping_mul(173).wrapping_add(29)) % 997) as f32 / 997.0 * rect.width();
            let y = rect.top() + ((index.wrapping_mul(311).wrapping_add(71)) % 991) as f32 / 991.0 * rect.height();
            let radius = if index % 9 == 0 { 1.8 } else { 0.9 };
            painter.circle_filled(Pos2::new(x, y), radius, Color32::from_rgba_unmultiplied(157, 189, 225, if index % 3 == 0 { 150 } else { 75 }));
        }
        let Some(snapshot) = self.current_snapshot() else {
            ui.label("The renderer-neutral map snapshot could not be built.");
            return;
        };
        let positions: BTreeMap<_, _> = snapshot.nodes.iter().map(|node| {
            (node.id, canvas_position(node.position, node.id.0, rect))
        }).collect();

        for edge in &snapshot.edges {
            if let (Some(from), Some(to)) = (positions.get(&edge.from), positions.get(&edge.to)) {
                let selected_lane = edge.from.0 == self.selected_system || edge.to.0 == self.selected_system;
                painter.line_segment([*from, *to], Stroke::new(if selected_lane { 5.0_f32 } else { 2.0_f32 }, Color32::from_rgba_unmultiplied(67, 140, 191, if selected_lane { 55 } else { 32 })));
                painter.line_segment([*from, *to], Stroke::new(if selected_lane { 1.8_f32 } else { 1.0_f32 }, if selected_lane { Color32::from_rgb(88, 183, 234) } else { Color32::from_rgb(62, 91, 124) }));
            }
        }

        let mut clicked_system = None;
        for node in &snapshot.nodes {
            let Some(position) = positions.get(&node.id) else { continue; };
            let id = node.id.0;
            let selected = id == self.selected_system;
            let color = Color32::from_rgba_unmultiplied(node.style.fill_rgba[0], node.style.fill_rgba[1], node.style.fill_rgba[2], node.style.fill_rgba[3]);
            if selected {
                painter.circle_filled(*position, 25.0, Color32::from_rgba_unmultiplied(75, 171, 239, 35));
            }
            painter.circle_filled(*position, if selected { 11.0 } else { 8.0 }, color);
            painter.circle_stroke(*position, if selected { 14.0 } else { 10.0 }, Stroke::new(if selected { 2.5_f32 } else { 1.2_f32 }, if selected { Color32::from_rgb(255, 225, 148) } else { Color32::from_rgb(205, 224, 242) }));
            painter.text(*position + Vec2::new(0.0, 19.0), Align2::CENTER_TOP, &node.key, egui::FontId::proportional(if selected { 12.5 } else { 10.5 }), if selected { Color32::WHITE } else { Color32::from_rgb(177, 194, 214) });
            let hit = Rect::from_center_size(*position, Vec2::splat(34.0));
            let response = ui.interact(hit, Id::new(("star_system", id)), Sense::click());
            if response.clicked() { clicked_system = Some(id); }
            response.on_hover_text(format!("{} • E {} / M {} / S {}", self.system(id).name, self.system(id).energy, self.system(id).minerals, self.system(id).science));
        }
        if let Some(id) = clicked_system { self.selected_system = id; }
        painter.text(rect.left_top() + Vec2::splat(12.0), Align2::LEFT_TOP, format!("{} SYSTEMS  •  {} HYPERLANES", snapshot.nodes.len(), snapshot.edges.len() / 2), egui::FontId::proportional(10.0), Color32::from_rgb(120, 151, 185));
    }

    fn system_inspector(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("system_inspector").exact_width(250.0).resizable(false).show(ctx, |ui| {
            let system = self.selected_system().clone();
            ui.add_space(9.0);
            ui.label(egui::RichText::new("SYSTEM INTELLIGENCE").size(10.0).strong().color(Color32::from_rgb(109, 162, 208)));
            ui.add_space(5.0);
            ui.heading(egui::RichText::new(system.name).size(19.0).color(Color32::WHITE));
            let owner = match self.owner(system.id) {
                Some(id) if id == EMPIRE_ID => "United Terran Republic",
                Some(_) => "Helios Compact",
                None => "Unclaimed",
            };
            ui.label(egui::RichText::new(owner).color(Color32::from_rgb(152, 177, 201)));
            ui.add_space(6.0);
            ui.label(system.description);
            ui.separator();
            ui.label(egui::RichText::new("LOCAL OUTPUT").size(10.0).strong().color(Color32::from_rgb(109, 162, 208)));
            for (label, value, color) in [
                ("Energy", system.energy, Color32::from_rgb(246, 198, 93)),
                ("Minerals", system.minerals, Color32::from_rgb(117, 190, 224)),
                ("Science", system.science, Color32::from_rgb(190, 157, 223)),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("+{value}")).strong().color(color));
                    });
                });
            }
            ui.label(format!("Population: {}", system.population));
            ui.separator();
            let can_colonize = self.can_colonize(system.id);
            if self.owner(system.id).is_none() {
                if ui.add_enabled(can_colonize, egui::Button::new("Establish colony  •  10 E / 15 M").min_size(Vec2::new(ui.available_width(), 32.0))).clicked() {
                    self.colonize_selected();
                }
                if !can_colonize {
                    ui.label(egui::RichText::new("Requires an owned neighboring system and sufficient reserves.").size(10.0).color(Color32::GRAY));
                }
            } else if self.owner(system.id) == Some(EMPIRE_ID) {
                ui.label(egui::RichText::new("✓ Under Terran administration").color(Color32::from_rgb(117, 202, 145)));
            }
            if ui.add_sized(Vec2::new(ui.available_width(), 30.0), egui::Button::new("Plot science-ship route")).clicked() {
                self.send_scout();
            }
            if let Some(stack) = self.campaign.gameplay().military.stacks().get(&SCOUT_ID) {
                let location = self.system(stack.location.0).name;
                ui.label(egui::RichText::new(format!("Science ship: {location}  •  Supply {}", stack.supply)).size(10.0).color(Color32::from_rgb(151, 176, 201)));
            }
            ui.separator();
            if let Some((name, score)) = self.ai_recommendation() {
                ui.label(egui::RichText::new("AI COLONIZATION ADVISOR").size(10.0).strong().color(Color32::from_rgb(109, 162, 208)));
                ui.label(format!("Priority target: {name}"));
                ui.label(egui::RichText::new(format!("Deterministic utility score: {score}")).size(10.0).color(Color32::GRAY));
            }
        });
    }

    fn empire_view(&mut self, ui: &mut egui::Ui) {
        ui.heading("THE TERRAN REPUBLIC");
        ui.label(egui::RichText::new("Empire administration • Economy • Population").color(Color32::from_rgb(145, 164, 189)));
        ui.add_space(10.0);
        ui.columns(3, |columns| {
            stat_card(&mut columns[0], "CONTROLLED SYSTEMS", &self.empire_system_count().to_string(), "of 12 generated systems");
            stat_card(&mut columns[1], "POPULATION", &format_population(self.empire_population()), "across controlled systems");
            stat_card(&mut columns[2], "SIMULATION TICK", &self.campaign.simulation().state().tick().0.to_string(), "authoritative integer time");
        });
        ui.add_space(12.0);
        ui.group(|ui| {
            ui.heading("Production network");
            for (index, label, tint) in [
                (0, "Energy", Color32::from_rgb(246, 198, 93)),
                (1, "Minerals", Color32::from_rgb(117, 190, 224)),
                (2, "Food", Color32::from_rgb(117, 202, 145)),
                (3, "Alloys", Color32::from_rgb(190, 157, 223)),
            ] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(label).color(tint));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(self.resource_stock(index).to_string()).strong());
                    });
                });
            }
            ui.separator();
            ui.label("Production rules execute in stable ID order. Population needs are consumed after production is planned.");
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Population");
            ui.label("Core entity components represent empire identity and government metadata.");
            ui.label("The gameplay population module tracks a separate population group with food needs and ideology shares.");
            ui.label(format!("Food stock after needs: {}", self.resource_stock(2)));
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Strategic balance of power");
            ui.columns(2, |columns| {
                columns[0].heading("United Terran Republic");
                columns[0].label(format!("{} systems", self.empire_system_count()));
                columns[0].label(format!("{} population", format_population(self.empire_population())));
                columns[0].label(format!("{} fleets", self.player_fleet_count()));
                columns[0].label(format!("{} science / tick", self.systems.iter().filter(|system| self.owner(system.id) == Some(EMPIRE_ID)).map(|system| system.science).sum::<i64>()));
                columns[1].heading("Helios Compact");
                columns[1].label(format!("{} systems", self.rival_system_count()));
                columns[1].label(format!("{} population", format_population(self.rival_population())));
                columns[1].label(format!("{} fleets", self.rival_fleet_count()));
                columns[1].label(format!("{} AI turns", self.rival_ai_turns()));
            });
            ui.label(format!("Helios policy: {} — {}", self.rival_ai_text("policy"), self.rival_ai_text("last_action")));
        });
        ui.add_space(10.0);
        let mut commission_fleet = false;
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("Fleet command");
                let enabled = self.resource_stock(0) >= 10 && self.resource_stock(3) >= 8;
                if ui.add_enabled(enabled, egui::Button::new("Commission patrol fleet  •  10 E / 8 A")).clicked() {
                    commission_fleet = true;
                }
            });
            ui.label("New patrol groups enter service at your first controlled system. Science ship routes remain independently controlled from the galaxy inspector.");
            ui.separator();
            for stack in self.campaign.gameplay().military.stacks().values() {
                let owner = if stack.owner == EMPIRE_ENTITY { "Terran Republic" } else { "Helios Compact" };
                let location = self.system(stack.location.0).name;
                ui.label(format!("Fleet #{}  •  {}  •  {}  •  strength {}  •  supply {}", stack.id.0, owner, location, stack.strength, stack.supply));
            }
        });
        if commission_fleet {
            self.commission_player_fleet();
        }
    }

    fn research_view(&self, ui: &mut egui::Ui) {
        ui.heading("SCIENCE DIRECTORATE");
        ui.label(egui::RichText::new("Technology prerequisites and deterministic research progress").color(Color32::from_rgb(145, 164, 189)));
        ui.add_space(12.0);
        for (id, name, description, required) in [
            ("stellar_cartography", "Stellar Cartography", "Improves long-range surveys and reveals routes through uncharted space.", 60_u64),
            ("quantum_drives", "Quantum Drive Theory", "Unlocks faster strategic movement along the hyperlane network.", 100_u64),
        ] {
            let complete = self.campaign.gameplay().research.complete(EMPIRE_ENTITY, id);
            let progress = self.research_progress.get(id).copied().unwrap_or(0).min(required);
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.heading(name);
                    if complete { ui.label(egui::RichText::new("COMPLETED").strong().color(Color32::from_rgb(117, 202, 145))); }
                    else { ui.label(egui::RichText::new(format!("{progress}/{required} RP")).color(Color32::from_rgb(190, 157, 223))); }
                });
                ui.label(description);
                ui.add(egui::ProgressBar::new(if complete { 1.0 } else { progress as f32 / required as f32 }).show_percentage());
                if id == "quantum_drives" && !self.campaign.gameplay().research.complete(EMPIRE_ENTITY, "stellar_cartography") {
                    ui.label(egui::RichText::new("Prerequisite: Stellar Cartography").size(10.0).color(Color32::GRAY));
                }
            });
            ui.add_space(8.0);
        }
        ui.group(|ui| {
            ui.heading("Research pipeline");
            ui.label("Research points are applied by the optional gameplay research module at each campaign tick.");
            ui.separator();
            ui.heading("Helios Compact research");
            for (id, label) in [("helios_phase_array", "Phase Array"), ("helios_fabrication", "Advanced Fabrication")] {
                let complete = self.campaign.gameplay().research.complete(RIVAL_ENTITY, id);
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(if complete { "COMPLETED" } else { "IN PROGRESS" }).color(if complete { Color32::from_rgb(117, 202, 145) } else { Color32::from_rgb(190, 157, 223) }));
                    });
                });
            }
            ui.label(format!("Helios science bonus from AI priorities: +{} RP / tick", self.rival_ai_int("research_bonus")));
            ui.label("Completion and prerequisite checks are part of the serialized gameplay state.");
        });
    }

    fn diplomacy_view(&self, ui: &mut egui::Ui) {
        ui.heading("FOREIGN OFFICE");
        ui.label(egui::RichText::new("Diplomatic relations • Treaties • Empire identity").color(Color32::from_rgb(145, 164, 189)));
        ui.add_space(12.0);
        ui.group(|ui| {
            ui.heading("Helios Compact");
            let relation = self.campaign.gameplay().diplomacy.relation(EMPIRE_ENTITY, RIVAL_ENTITY);
            let descriptor = if relation > 5_000 { "Friendly" } else if relation > 0 { "Cautiously cooperative" } else if relation < -5_000 { "Hostile" } else { "Wary" };
            ui.label(format!("Relations: {relation} bp  •  {descriptor}"));
            ui.add(egui::ProgressBar::new((f32::from(relation) + 10_000.0) / 20_000.0).show_percentage());
            ui.separator();
            ui.label("Active agreement: Research Pact");
            ui.label("The treaty is stored in the diplomacy module and has a deterministic expiry tick.");
            ui.separator();
            ui.heading("Rival intelligence");
            ui.label(format!("Controlled systems: {}  •  Population: {}", self.rival_system_count(), format_population(self.rival_population())));
            ui.label(format!("AI turns: {}  •  Fleets: {}", self.rival_ai_turns(), self.rival_fleet_count()));
            ui.label(format!("Current policy: {}", self.rival_ai_text("policy")));
            ui.label(format!("Last directive: {}", self.rival_ai_text("last_action")));
            ui.label(format!("Last AI tick: {}  •  Utility: {}", self.rival_ai_int("last_tick"), self.rival_ai_int("last_score")));
            ui.separator();
            ui.label("Helios stockpiles");
            for (label, index) in [("Energy", 0), ("Minerals", 1), ("Food", 2), ("Alloys", 3)] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(self.rival_stock(index).to_string()).strong());
                    });
                });
            }
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Diplomacy data model");
            ui.label("Empires are generic core entities. Bilateral relations, treaties, wars and peace offers are kept in the optional diplomacy state.");
            ui.label("No diplomacy is resolved from frame timing: changes advance on simulation ticks.");
        });
    }

    fn run_engine_probes(&mut self) {
        self.engine_probe_results = vec![
            (
                "Procedural galaxy generation".to_owned(),
                format!(
                    "OK • seed {} generated {} star systems and {} directed hyperlanes",
                    self.galaxy_seed,
                    self.campaign.simulation().state().map_graph().nodes().len(),
                    self.campaign.simulation().state().map_graph().edges().len(),
                ),
            ),
            ("Raster region-map import".to_owned(), probe_result(run_raster_import_probe())),
            ("Content packages and system schedule".to_owned(), probe_result(run_content_probe())),
            ("Lua mod command bridge".to_owned(), probe_result(run_lua_probe())),
            ("Deterministic runtime host".to_owned(), probe_result(run_runtime_probe())),
            ("Command replay and verification".to_owned(), probe_result(run_replay_probe())),
            ("Rival empire strategic AI".to_owned(), probe_result(run_rival_ai_probe())),
            ("Logistics and combat".to_owned(), probe_result(run_logistics_combat_probe())),
            ("Lockstep peer coordination".to_owned(), probe_result(run_lockstep_probe())),
        ];
    }

    fn engine_lab(&mut self, ui: &mut egui::Ui) {
        let tick = self.campaign.simulation().state().tick().0;
        let countries = self.campaign.simulation().state().countries().len();
        let provinces = self.campaign.simulation().state().provinces().len();
        let nodes = self.campaign.simulation().state().map_graph().nodes().len();
        let edges = self.campaign.simulation().state().map_graph().edges().len();
        let queued = self.campaign.simulation().queued_commands().len();
        let entities = self.campaign.simulation().state().entities().entities().len();
        let date = self.campaign.simulation().calendar_date()
            .map(|date| format!("{:04}-{:02}-{:02}", date.year, date.month, date.day))
            .unwrap_or_else(|_| "unavailable".to_owned());
        let hash = self.last_hash.clone();

        ui.heading("MOLTKE ENGINE LAB");
        ui.label(egui::RichText::new("Live diagnostics and executable probes for the v1 engine modules").color(Color32::from_rgb(145, 164, 189)));
        ui.add_space(10.0);
        ui.columns(2, |columns| {
            columns[0].group(|ui| {
                ui.heading("Authoritative simulation");
                ui.label(format!("Tick: {tick}  •  Date: {date}"));
                ui.label(format!("Countries: {countries}"));
                ui.label(format!("Provinces / star systems: {provinces}"));
                ui.label(format!("Map nodes: {nodes}"));
                ui.label(format!("Directed hyperlanes: {edges}"));
                ui.label(format!("Queued commands: {queued}"));
                ui.label(format!("Generic entities: {entities}"));
                ui.label(format!("Galaxy seed: {}", self.galaxy_seed));
            });
            columns[1].group(|ui| {
                ui.heading("Determinism");
                ui.label("Canonical state checksum");
                ui.label(egui::RichText::new(hash).monospace().color(Color32::from_rgb(117, 202, 145)));
                ui.label("Seeded RNG • ordered commands • integer ticks");
                ui.label("Checksum is diagnostic, not cryptographic.");
            });
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Enabled gameplay modules");
            ui.horizontal_wrapped(|ui| {
                for name in ["Economy", "Population", "Research", "Diplomacy", "Military", "Missions"] {
                    ui.label(egui::RichText::new(format!("✓ {name}")).color(Color32::from_rgb(117, 202, 145)));
                }
            });
            ui.label("Campaign::advance_tick plans economy work, evaluates event triggers, applies core commands and commits enabled gameplay modules in a stable phase order.");
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("Executable engine component showcase");
                if ui.button("Run all module probes").clicked() {
                    self.run_engine_probes();
                }
            });
            ui.label(egui::RichText::new("Each probe runs against an isolated test simulation and does not mutate this live campaign.").size(10.0).color(Color32::GRAY));
            for (name, detail) in &self.engine_probe_results {
                ui.separator();
                ui.label(egui::RichText::new(name).strong().color(Color32::from_rgb(125, 196, 255)));
                ui.label(detail);
            }
            if self.engine_probe_results.is_empty() {
                ui.label("No probes have been run yet.");
            }
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Why these engine components matter for strategy games");
            for feature in [
                "moltke-core: authoritative world state, typed commands, calendars, saves, deterministic replays and checksums",
                "moltke-map: reproducible procedural generation and raster-to-region graph import",
                "moltke-content: dependency-resolved packages, virtual file overlays, localization and validated system schedules",
                "moltke-modding: isolated Lua scripting with memory / instruction limits and a typed command bridge",
                "moltke-runtime: registered Rust systems planned against a shared immutable snapshot",
                "moltke-gameplay: reusable economy, population, research, diplomacy, logistics, military, combat and mission models",
                "moltke-events: trigger-driven decisions and deterministic command effects",
                "moltke-ai: parallel utility scoring with stable tie-breaking",
                "moltke-presentation: renderer-neutral map snapshots and data-bound UI payloads",
                "moltke-net: peer tick barriers and state-hash checks; transport is supplied by the host game",
            ] {
                ui.label(egui::RichText::new(format!("• {feature}")).size(10.5));
            }
        });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.heading("Campaign persistence");
            ui.label(format!("Save file: {}", self.save_path));
            ui.label("Use Save / Load in the top command deck. Campaign JSON includes core simulation data, generated galaxy metadata and optional gameplay state.");
        });
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_line").exact_height(34.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(egui::RichText::new("MOLTKE").strong().color(Color32::from_rgb(111, 178, 224)));
                ui.separator();
                ui.label(egui::RichText::new(&self.message).size(11.0).color(Color32::from_rgb(183, 198, 215)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("TICK {}", self.campaign.simulation().state().tick().0)).monospace().size(10.0).color(Color32::GRAY));
                });
            });
        });
    }

    fn event_window(&mut self, ctx: &egui::Context) {
        let pending = self.campaign.simulation().state().event_runtime().pending().values().next().cloned();
        if let Some(event) = pending {
            let anomaly_system = self.system(7).name;
            egui::Window::new(format!("UNIDENTIFIED SIGNAL  //  {anomaly_system}"))
                .id(Id::new("nyx_anomaly_event"))
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .default_width(430.0)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new("SCIENCE DIVISION PRIORITY TRANSMISSION").size(9.0).strong().color(Color32::from_rgb(117, 190, 224)));
                    ui.add_space(8.0);
                    ui.heading("A signal beneath the ice");
                    ui.label(format!("A repeating pattern has been detected in {anomaly_system}. The signal appears to contain structured data, but its origin is unknown."));
                    ui.add_space(10.0);
                    if ui.button("Decode the transmission  •  gain anomaly insight").clicked() {
                        self.choose_event("decode");
                    }
                    if ui.button("Quarantine the signal  •  proceed cautiously").clicked() {
                        self.choose_event("quarantine");
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(format!("Event instance {}  •  triggered at tick {}", event.instance_id.0, event.triggered_at.0)).size(9.0).color(Color32::GRAY));
                });
        }
    }
}

impl eframe::App for Game {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_frame);
        self.last_frame = now;
        let _ = self.clock.accumulate(elapsed);
        let due = if self.clock.is_paused() { 0 } else { self.clock.take_due_ticks(8) };
        for _ in 0..due { self.advance_tick(); }

        self.top_bar(ctx);
        self.sidebar(ctx);
        self.bottom_bar(ctx);
        if self.screen == Screen::Galaxy {
            self.system_inspector(ctx);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                match self.screen {
                    Screen::Galaxy => self.galaxy_view(ui),
                    Screen::Empire => self.empire_view(ui),
                    Screen::Research => self.research_view(ui),
                    Screen::Diplomacy => self.diplomacy_view(ui),
                    Screen::EngineLab => self.engine_lab(ui),
                }
            });
        });
        self.event_window(ctx);
        if self.screen == Screen::EngineLab {
            // The editable path is exposed in the top-level save/load actions;
            // this page is intentionally a read-only diagnostic view.
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn generate_galaxy(seed: u64) -> (Vec<StarSystem>, MapGraph) {
    const STAR_NAMES: [&str; 16] = [
        "SOL", "KEPLER", "VEGA", "EPSILON ERIDANI", "SIRIUS", "TAU CETI",
        "NYX", "PROCYON", "ARCTURUS", "MINTAKA", "CALLISTO", "ZEPHYR",
        "ALTAIR", "NEMESIS", "AURELIA", "HELIOS",
    ];
    const TERRAIN_DESCRIPTIONS: [&str; 5] = [
        "Sparse system with quiet orbital lanes and a few scattered resource sites.",
        "A mineral-rich system with several unusual asteroid formations.",
        "A balanced system with stable worlds and promising industrial sites.",
        "A high-energy system with active stellar phenomena and research potential.",
        "An exceptional frontier system with complex signals and rare materials.",
    ];

    let generated = generate_grid(
        GridConfig {
            width: 4,
            height: 3,
            first_node_id: 1,
            first_edge_id: 1,
            wrap_x: false,
            wrap_y: false,
        },
        seed,
    ).expect("bounded galaxy grid generation must succeed");

    let name_offset = (seed % STAR_NAMES.len() as u64) as usize;
    let mut systems = Vec::with_capacity(12);
    let mut graph = MapGraph::default();

    for index in 0..12_u32 {
        let id = index + 1;
        let node_id = moltke_core::NodeId(id);
        let source_node = generated.graph.nodes().get(&node_id).expect("generated node exists");
        let source_position = source_node.position.expect("generated node has a position");
        let terrain = u32::from(*generated.terrain_by_node.get(&node_id).expect("terrain generated for every node"));
        let jitter_x = i64::from((terrain + id % 3) % 4) * 11 - 16;
        let jitter_y = i64::from((terrain * 3 + id % 5) % 5) * 8 - 16;
        let x = 50 + source_position.x * 270 + if source_position.y % 2 == 1 { 70 } else { 0 } + jitter_x;
        let y = 40 + source_position.y * 270 + if source_position.x % 2 == 1 { 30 } else { 0 } + jitter_y;
        let name_index = (name_offset + index as usize * 5) % STAR_NAMES.len();
        let name = STAR_NAMES[name_index];
        let population = match id {
            1 => 8_400,
            5 => 2_100,
            3 => 5_200,
            8 => 3_800,
            _ => 0,
        };

        let mut tags = source_node.tags.clone();
        tags.insert("star_system".to_owned());
        tags.insert(format!("system_class_{terrain}"));
        if matches!(id, 1 | 5) {
            tags.insert("terran_space".to_owned());
        }
        if matches!(id, 3 | 8) {
            tags.insert("helios_space".to_owned());
        }

        graph.add_node(MapNode {
            id: node_id,
            key: name.to_owned(),
            position: Some(Position3 { x, y, z: i64::from(terrain) }),
            tags,
        }).expect("unique generated star system");

        systems.push(StarSystem {
            id,
            name,
            x,
            y,
            energy: 2 + i64::from((terrain + id % 3) % 5),
            minerals: 2 + i64::from((terrain * 2 + id % 4) % 6),
            science: 1 + i64::from(((4 - terrain) + id % 5) % 6),
            population,
            description: TERRAIN_DESCRIPTIONS[terrain as usize],
        });
    }

    for edge in generated.graph.edges().values() {
        graph.add_edge(edge.clone()).expect("generated hyperlane IDs are unique");
    }

    // Add optional long-range lanes from the seeded terrain profile. The grid
    // guarantees connectivity; these extra links make each galaxy's route
    // topology a little less regular without sacrificing reproducibility.
    let candidate_links = [
        (1_u32, 6_u32), (2, 5), (2, 7), (3, 8), (4, 9),
        (5, 10), (6, 11), (7, 12), (1, 8), (4, 7),
    ];
    let mut next_edge_id = generated.graph.edges().keys()
        .map(|edge_id| edge_id.0)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    for (index, (from, to)) in candidate_links.into_iter().enumerate() {
        let from_terrain = u64::from(*generated.terrain_by_node.get(&moltke_core::NodeId(from)).expect("source terrain"));
        let to_terrain = u64::from(*generated.terrain_by_node.get(&moltke_core::NodeId(to)).expect("target terrain"));
        if (from_terrain + to_terrain + seed + index as u64).is_multiple_of(3) {
            for (source, target) in [(from, to), (to, from)] {
                let target_terrain = *generated.terrain_by_node.get(&moltke_core::NodeId(target)).expect("target terrain");
                graph.add_edge(moltke_core::MapEdge {
                    id: moltke_core::EdgeId(next_edge_id),
                    from: moltke_core::NodeId(source),
                    to: moltke_core::NodeId(target),
                    base_cost: u32::from(target_terrain) + 1,
                    tags: BTreeSet::from(["generated_route".to_owned(), "long_range_lane".to_owned()]),
                }).expect("unique optional hyperlane");
                next_edge_id = next_edge_id.checked_add(1).expect("bounded optional lane count");
            }
        }
    }
    (systems, graph)
}


fn probe_result(result: Result<String, String>) -> String {
    match result {
        Ok(detail) => format!("OK • {detail}"),
        Err(error) => format!("FAILED • {error}"),
    }
}

fn run_raster_import_probe() -> Result<String, String> {
    let red = Rgb(220, 65, 65);
    let blue = Rgb(65, 125, 220);
    let raster = RgbRaster {
        width: 4,
        height: 2,
        pixels: vec![red, red, blue, blue, red, red, blue, blue],
    };
    let palette = BTreeMap::from([
        (red, RegionDefinition {
            node: MapNode {
                id: moltke_core::NodeId(1),
                key: "terra".to_owned(),
                position: None,
                tags: BTreeSet::from(["homeworld".to_owned()]),
            },
            movement_cost: 2,
        }),
        (blue, RegionDefinition {
            node: MapNode {
                id: moltke_core::NodeId(2),
                key: "frontier".to_owned(),
                position: None,
                tags: BTreeSet::from(["frontier".to_owned()]),
            },
            movement_cost: 3,
        }),
    ]);
    let imported = import_region_map(&raster, &palette, None, None, 1)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "{} raster provinces became {} graph nodes and {} directed border edges",
        raster.pixels.len(),
        imported.graph.nodes().len(),
        imported.graph.edges().len(),
    ))
}

fn run_content_probe() -> Result<String, String> {
    let content_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("content");
    let game_manifest_source = std::fs::read_to_string(content_root.join("game.toml"))
        .map_err(|error| error.to_string())?;
    let manifest: GameManifest = toml::from_str(&game_manifest_source)
        .map_err(|error| error.to_string())?;
    manifest.validate().map_err(|error| format!("{error:?}"))?;

    let mut manifests = Vec::new();
    for package_id in ["stellar_base", "stellar_balance"] {
        let path = content_root.join("mods").join(package_id).join("manifest.toml");
        let source = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        let package: ModManifest = toml::from_str(&source)
            .map_err(|error| error.to_string())?;
        manifests.push(package);
    }
    let order = resolve_mod_order(&manifests, &["stellar_balance".to_owned()])
        .map_err(|error| format!("{error:?}"))?;

    let mut vfs = VirtualFileSystem::default();
    for package in &order {
        let package_defines_dir = content_root.join("mods").join(&package.id).join("defines");
        vfs.mount_directory(package.id.clone(), package_defines_dir)
            .map_err(|error| format!("{error:?}"))?;
    }

    let schedule_toml = std::fs::read_to_string(content_root.join("systems.toml"))
        .map_err(|error| error.to_string())?;
    let registry = SystemRegistry::from_toml("systems.toml", &schedule_toml)
        .map_err(|error| format!("{error:?}"))?;
    let effective = vfs.read_text("economy.toml")
        .map_err(|error| format!("{error:?}"))?
        .unwrap_or("missing");
    let fingerprint = vfs.fingerprint();
    let ordered_mods = order.iter().map(|item| item.id.as_str()).collect::<Vec<_>>().join(" → ");
    let scheduled = registry.schedule().iter().map(|item| item.id.as_str()).collect::<Vec<_>>().join(" → ");
    Ok(format!(
        "game manifest valid; mod order [{ordered_mods}]; {} mounted files, {} override(s); schedule [{scheduled}]; content fingerprint {fingerprint}; effective data: {}",
        vfs.files().count(),
        vfs.overrides().len(),
        effective.trim().replace('\n', ", "),
    ))
}

fn run_lua_probe() -> Result<String, String> {
    let sandbox = LuaSandbox::new(4_194_304)
        .map_err(|error| error.to_string())?;
    let mut simulation = Simulation::new(0x1A_2B_3C);
    let script_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts/species_bootstrap.lua");
    let script = std::fs::read_to_string(script_path)
        .map_err(|error| error.to_string())?;
    let commands = sandbox.execute_commands(
        "species_bootstrap.lua",
        &script,
        &simulation,
        PlayerId(77),
        10,
        50_000,
    ).map_err(|error| error.to_string())?;
    let command_count = commands.len();
    simulation.schedule_commands(commands)
        .map_err(|error| format!("{error:?}"))?;
    simulation.step().map_err(|error| format!("{error:?}"))?;
    let entity = simulation.state().entities().get(EntityId(501))
        .ok_or_else(|| "Lua-created entity was not committed".to_owned())?;
    if !entity.tags.contains("scripted_species") {
        return Err("Lua-created entity is missing its scripted tag".to_owned());
    }
    Ok(format!(
        "sandbox returned {command_count} validated typed commands; entity 501 now has tag scripted_species",
    ))
}

struct StarfieldRuntimeProbe;

impl RuntimeSystem for StarfieldRuntimeProbe {
    fn id(&self) -> &str {
        "demo.starfield_probe"
    }

    fn plan(
        &self,
        _state: &WorldState,
        context: &mut SystemContext,
    ) -> Result<Vec<CommandAction>, String> {
        let stat = StatId::new("runtime_signal")
            .map_err(|error| format!("{error:?}"))?;
        let sample = i64::try_from(context.rng().next_u64() % 50_001)
            .map_err(|error| error.to_string())?;
        Ok(vec![CommandAction::SetStat {
            entity: EntityId(808),
            stat,
            value: Fixed::from_raw(sample),
        }])
    }
}

fn run_runtime_probe() -> Result<String, String> {
    let schedule = r#"
[[systems]]
id = "demo.starfield_probe"
phase = "gameplay"
enabled_by_default = true
after = []
"#;
    let registry = SystemRegistry::from_toml("runtime-schedule.toml", schedule)
        .map_err(|error| format!("{error:?}"))?;
    let handlers: Vec<Box<dyn RuntimeSystem>> = vec![Box::new(StarfieldRuntimeProbe)];
    let host = RuntimeHost::new(&registry, None, handlers)
        .map_err(|error| error.to_string())?;
    let mut simulation = Simulation::new(0x8080);
    host.step(&mut simulation)
        .map_err(|error| error.to_string())?;
    let stat = StatId::new("runtime_signal").map_err(|error| format!("{error:?}"))?;
    let value = simulation.state().base_stat(EntityId(808), &stat).raw();
    Ok(format!(
        "scheduled Rust handler {:?} produced typed state update at tick {} (runtime_signal={value})",
        host.schedule(),
        simulation.state().tick().0,
    ))
}

fn run_replay_probe() -> Result<String, String> {
    let initial = Simulation::new(0x5EED);
    let mut replay = Replay::new(&initial).map_err(|error| format!("{error:?}"))?;
    let command = QueuedCommand::new(
        Tick(1),
        PlayerId(7),
        3,
        CommandAction::AddCountry {
            country_id: CountryId(77),
            tag: CountryTag::new("RPL").map_err(|error| error.to_string())?,
        },
    );
    replay.record_command(command.clone()).map_err(|error| format!("{error:?}"))?;
    let mut played = initial;
    played.schedule_command(command).map_err(|error| format!("{error:?}"))?;
    played.step().map_err(|error| format!("{error:?}"))?;
    replay.record_checkpoint(&played).map_err(|error| format!("{error:?}"))?;
    let encoded = replay.to_json().map_err(|error| format!("{error:?}"))?;
    let decoded = Replay::from_json(&encoded).map_err(|error| format!("{error:?}"))?;
    let report = decoded.verify_until(Tick(1)).map_err(|error| format!("{error:?}"))?;
    Ok(format!("{} command(s), one checkpoint verified; final state hash {}", decoded.commands().len(), report.final_hash))
}


fn run_logistics_combat_probe() -> Result<String, String> {
    let (_, graph) = generate_galaxy(0x10_61_57_1C);
    let mut gameplay = GameplayState::default();
    gameplay.enable(GameplayModule::Logistics);
    gameplay.enable(GameplayModule::Diplomacy);
    gameplay.enable(GameplayModule::Combat);

    let trader = EntityId(9_001);
    let partner = EntityId(9_002);
    let food = ResourceId::new("food").map_err(|error| format!("{error:?}"))?;
    gameplay.economy.set_stock(trader, food.clone(), 50)
        .map_err(|error| format!("{error:?}"))?;
    gameplay.economy.set_stock(partner, food.clone(), 0)
        .map_err(|error| format!("{error:?}"))?;

    let route_path = graph.shortest_path(
        moltke_core::NodeId(1),
        moltke_core::NodeId(2),
        &BTreeMap::new(),
    ).map_err(|error| format!("{error:?}"))?
        .ok_or_else(|| "no route found between the sample systems".to_owned())?;
    gameplay.logistics.add_route(TradeRoute {
        id: 1,
        from_owner: trader,
        to_owner: partner,
        resource: food,
        amount: 12,
        path: route_path,
    }, &graph).map_err(|error| format!("{error:?}"))?;

    gameplay.diplomacy.declare_war(War {
        id: 1,
        casus_belli: "frontier_conflict".to_owned(),
        attackers: BTreeSet::from([trader]),
        defenders: BTreeSet::from([partner]),
        warscore_bp: 0,
    }).map_err(|error| format!("{error:?}"))?;
    gameplay.combat.add_battle(Battle {
        id: 1,
        war_id: 1,
        location: moltke_core::NodeId(1),
        attacker: trader,
        defender: partner,
        attacker_strength: 80,
        defender_strength: 50,
    }, &graph).map_err(|error| format!("{error:?}"))?;

    let report = gameplay.advance_tick(Tick(1), &graph, &BTreeMap::new())
        .map_err(|error| format!("{error:?}"))?;
    let delivered = report.logistics.first()
        .map(|trade| trade.delivered)
        .unwrap_or(0);
    let attacker_won = report.combat.first()
        .map(|battle| battle.attacker_won)
        .unwrap_or(false);
    if delivered != 12 || !attacker_won {
        return Err(format!("unexpected probe result: delivered={delivered}, attacker_won={attacker_won}"));
    }
    Ok(format!("trade route delivered {delivered} food; combat resolved and attacker victory updated diplomacy war score"))
}

fn run_rival_ai_probe() -> Result<String, String> {
    let mut game = Game::new();
    for _ in 0..30 {
        game.advance_tick();
    }
    let systems = game.rival_system_count();
    let turns = game.rival_ai_turns();
    let fleets = game.rival_fleet_count();
    if systems <= 2 || turns < 8 || fleets < 1 {
        return Err(format!("rival AI did not reach expected milestones: systems={systems}, turns={turns}, fleets={fleets}"));
    }
    Ok(format!(
        "Helios executed {turns} deterministic decision turns; controls {systems} systems, fields {fleets} fleets; latest policy: {}",
        game.rival_ai_text("policy"),
    ))
}

fn run_lockstep_probe() -> Result<String, String> {
    let peers = [PlayerId(1), PlayerId(2)];
    let mut coordinator = LockstepCoordinator::new(peers)
        .map_err(|error| format!("{error:?}"))?;
    let mut simulation = Simulation::new(0x010C_57E9);
    let tick = Tick(1);
    coordinator.submit(PlayerId(1), tick, Vec::new(), Tick(0))
        .map_err(|error| format!("{error:?}"))?;
    coordinator.submit(PlayerId(2), tick, Vec::new(), Tick(0))
        .map_err(|error| format!("{error:?}"))?;
    let frame = coordinator.advance(&mut simulation)
        .map_err(|error| format!("{error:?}"))?;
    coordinator.verify_hash(PlayerId(1), tick, frame.state_hash)
        .map_err(|error| format!("{error:?}"))?;
    coordinator.verify_hash(PlayerId(2), tick, frame.state_hash)
        .map_err(|error| format!("{error:?}"))?;
    Ok(format!("{} peers passed the tick barrier; both hashes match at tick {}", coordinator.peers().len(), frame.tick.0))
}

fn canvas_position(position: Option<Position3>, id: u32, rect: Rect) -> Pos2 {
    let (x, y) = position.map(|value| (value.x, value.y))
        .unwrap_or_else(|| (100 + i64::from(id % 6) * 130, 100 + i64::from(id / 6) * 130));
    Pos2::new(
        rect.left() + x.clamp(0, 1_000) as f32 / 1_000.0 * rect.width(),
        rect.top() + y.clamp(0, 700) as f32 / 700.0 * rect.height(),
    )
}

fn format_population(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(ch);
    }
    formatted
}

fn stat_card(ui: &mut egui::Ui, title: &str, value: &str, subtitle: &str) {
    ui.group(|ui| {
        ui.label(egui::RichText::new(title).size(9.0).strong().color(Color32::from_rgb(115, 167, 210)));
        ui.label(egui::RichText::new(value).size(22.0).strong().color(Color32::WHITE));
        ui.label(egui::RichText::new(subtitle).size(10.0).color(Color32::GRAY));
    });
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Stellar Dominion — Moltke Engine v1")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1050.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Stellar Dominion — Moltke Engine v1",
        options,
        Box::new(|_| Ok(Box::new(Game::new()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_campaign_has_connected_system_graph_and_empire_ownership() {
        let game = Game::new();
        assert_eq!(game.campaign.simulation().state().map_graph().nodes().len(), 12);
        assert!(game.campaign.simulation().state().map_graph().edges().len() >= 34);
        assert_eq!(game.campaign.simulation().state().map_graph().edges().len() % 2, 0);
        assert_eq!(game.empire_system_count(), 2);
        assert!(game.can_colonize(2));
    }

    #[test]
    fn galaxy_generation_is_repeatable_for_the_same_seed() {
        let (first_systems, first_graph) = generate_galaxy(123_456);
        let (second_systems, second_graph) = generate_galaxy(123_456);
        assert_eq!(first_systems, second_systems);
        assert_eq!(first_graph.nodes(), second_graph.nodes());
        assert_eq!(first_graph.edges(), second_graph.edges());
        assert_eq!(first_systems.len(), 12);
    }

    #[test]
    fn different_galaxy_seeds_change_generated_system_profiles() {
        let (first_systems, _) = generate_galaxy(123_456);
        let (second_systems, _) = generate_galaxy(654_321);
        assert_ne!(first_systems, second_systems);
    }

    #[test]
    fn galaxy_seed_survives_campaign_save_round_trip() {
        let game = Game::new_with_seed(987_654);
        let save = game.campaign.to_save_json().expect("campaign serializes");
        let loaded = Campaign::from_save_json(&save).expect("campaign reloads");
        let saved_seed = loaded.simulation().state().entities()
            .get(GALAXY_META_ENTITY)
            .and_then(|entity| entity.components.get("campaign"))
            .and_then(|fields| fields.get("galaxy_seed"));
        assert_eq!(saved_seed, Some(&ComponentValue::Integer(987_654)));
    }

    #[test]
    fn engine_component_probes_execute_successfully() {
        assert!(run_raster_import_probe().is_ok());
        assert!(run_content_probe().is_ok());
        assert!(run_lua_probe().is_ok());
        assert!(run_runtime_probe().is_ok());
        assert!(run_replay_probe().is_ok());
        assert!(run_logistics_combat_probe().is_ok());
        assert!(run_rival_ai_probe().is_ok());
        assert!(run_lockstep_probe().is_ok());
    }

    #[test]
    fn campaign_save_round_trip_preserves_authoritative_tick_and_gameplay() {
        let game = Game::new();
        let save = game.campaign.to_save_json().expect("campaign serializes");
        let loaded = Campaign::from_save_json(&save).expect("campaign reloads");
        assert_eq!(loaded.simulation().state().tick(), game.campaign.simulation().state().tick());
        assert_eq!(loaded.gameplay().economy.stock(EMPIRE_ENTITY, &game.resource_ids[0]), game.resource_stock(0));
        assert!(!loaded.gameplay().research.complete(EMPIRE_ENTITY, "stellar_cartography"));
    }

    #[test]
    fn event_runtime_opens_a_player_choice_after_its_trigger_tick() {
        let mut game = Game::new();
        for _ in 0..18 { game.advance_tick(); }
        assert_eq!(game.campaign.simulation().state().event_runtime().pending().len(), 1);
        game.choose_event("decode");
        game.advance_tick();
        assert_eq!(game.campaign.simulation().state().base_stat(EMPIRE_ENTITY, &StatId::new("anomaly_insight").expect("stat")).raw(), 30_000);
    }

    #[test]
    fn rival_ai_expands_and_replays_identically_for_matching_seeds() {
        let mut first = Game::new_with_seed(424_242);
        let mut second = Game::new_with_seed(424_242);
        for _ in 0..30 {
            first.advance_tick();
            second.advance_tick();
        }
        assert!(first.rival_system_count() > 2);
        assert!(first.rival_ai_turns() >= 8);
        assert_eq!(first.rival_ai_turns(), second.rival_ai_turns());
        assert_eq!(first.rival_ai_text("last_action"), second.rival_ai_text("last_action"));
        assert_eq!(first.rival_stock(0), second.rival_stock(0));
        for id in 1..=12 {
            assert_eq!(first.owner(id), second.owner(id));
        }
    }

    #[test]
    fn rival_ai_state_and_economy_survive_campaign_save_round_trip() {
        let mut game = Game::new();
        for _ in 0..18 {
            game.advance_tick();
        }
        let save = game.campaign.to_save_json().expect("campaign serializes");
        let loaded = Campaign::from_save_json(&save).expect("campaign reloads");
        assert_eq!(
            loaded.gameplay().economy.stock(RIVAL_ENTITY, &game.resource_ids[0]),
            game.rival_stock(0),
        );
        let ai_fields = loaded.simulation().state().entities().get(RIVAL_ENTITY)
            .and_then(|entity| entity.components.get("ai_directive"))
            .expect("rival AI component persists");
        assert_eq!(ai_fields.get("turns"), Some(&ComponentValue::Integer(game.rival_ai_int("turns"))));
        assert_eq!(ai_fields.get("last_action"), Some(&ComponentValue::Text(game.rival_ai_text("last_action"))));
    }

    #[test]
    fn deterministic_ai_advisor_returns_same_frontier_target() {
        let game = Game::new();
        assert_eq!(game.ai_recommendation(), game.ai_recommendation());
    }
}
