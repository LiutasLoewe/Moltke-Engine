//! Optional, genre-neutral gameplay state and deterministic rule helpers.

use moltke_core::{
    ClockError, CommandOutcome, EdgeId, EntityId, MapGraph, NodeId, Path, QueuedCommand,
    Simulation, Tick,
};
use moltke_events::{
    DecisionCatalog, DecisionEngine, DecisionEngineError, DecisionHistory, EventCatalog,
    EventEngine, EventEngineError,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const CAMPAIGN_SAVE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameplayModule {
    Diplomacy,
    Economy,
    Military,
    Population,
    Logistics,
    Combat,
    Research,
    Missions,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct GameplayState {
    active_modules: BTreeSet<GameplayModule>,
    pub diplomacy: DiplomacyState,
    #[serde(default)]
    pub territories: TerritoryOwnership,
    #[serde(default)]
    pub decision_history: DecisionHistory,
    pub economy: EconomyState,
    pub military: MilitaryState,
    pub logistics: LogisticsState,
    pub combat: CombatState,
    pub research: ResearchState,
    pub missions: MissionState,
}

impl GameplayState {
    pub fn enable(&mut self, module: GameplayModule) {
        self.active_modules.insert(module);
    }

    pub fn disable(&mut self, module: GameplayModule) {
        self.active_modules.remove(&module);
    }

    pub fn is_enabled(&self, module: GameplayModule) -> bool {
        self.active_modules.contains(&module)
    }

    pub fn enabled_modules(&self) -> &BTreeSet<GameplayModule> {
        &self.active_modules
    }

    /// Accepts peace terms and applies any territorial transfers atomically.
    pub fn accept_peace(&mut self, offer_id: u64) -> Result<PeaceOffer, GameplayError> {
        self.diplomacy
            .accept_peace_with_territories(offer_id, &mut self.territories)
    }

    pub fn validate(&self, graph: &MapGraph) -> Result<(), GameplayError> {
        self.diplomacy.validate()?;
        self.territories.validate(graph)?;
        self.economy.validate()?;
        self.military.validate(graph)?;
        self.logistics.validate(graph)?;
        self.combat.validate(graph)?;
        self.research.validate()?;
        self.missions.validate()?;
        Ok(())
    }

    /// Advances enabled modules in a fixed order. Call once after the core
    /// simulation has completed the same tick.
    pub fn advance_tick(
        &mut self,
        tick: Tick,
        graph: &MapGraph,
        cost_overrides: &BTreeMap<EdgeId, Option<u32>>,
    ) -> Result<GameplayTickReport, GameplayError> {
        let plan = self.prepare_tick(tick)?;
        Ok(self.apply_tick(tick, plan, graph, cost_overrides))
    }

    fn prepare_tick(&self, tick: Tick) -> Result<GameplayTickPlan, GameplayError> {
        let economy = self.economy.plan_tick(
            self.is_enabled(GameplayModule::Economy),
            self.is_enabled(GameplayModule::Population),
        )?;
        let expired_treaties = if self.is_enabled(GameplayModule::Diplomacy) {
            self.diplomacy
                .treaties
                .iter()
                .filter(|(_, treaty)| treaty.expires_at.is_some_and(|end| end <= tick))
                .map(|(id, _)| *id)
                .collect()
        } else {
            Vec::new()
        };
        Ok(GameplayTickPlan {
            expired_treaties,
            economy,
        })
    }

    fn apply_tick(
        &mut self,
        tick: Tick,
        plan: GameplayTickPlan,
        graph: &MapGraph,
        cost_overrides: &BTreeMap<EdgeId, Option<u32>>,
    ) -> GameplayTickReport {
        let GameplayTickPlan {
            expired_treaties,
            economy,
        } = plan;
        for treaty_id in &expired_treaties {
            self.diplomacy.treaties.remove(treaty_id);
        }
        self.economy
            .commit_inventory_updates(economy.inventory_updates);
        let movement = if self.is_enabled(GameplayModule::Military) {
            self.military.advance_movement(graph, cost_overrides)
        } else {
            Vec::new()
        };
        let logistics = if self.is_enabled(GameplayModule::Logistics) {
            self.logistics.advance_routes(&mut self.economy)
        } else {
            Vec::new()
        };
        let combat = if self.is_enabled(GameplayModule::Combat) {
            self.combat.resolve_battles(&mut self.diplomacy)
        } else {
            Vec::new()
        };
        let research = if self.is_enabled(GameplayModule::Research) {
            self.research.advance_all()
        } else {
            Vec::new()
        };
        let missions = if self.is_enabled(GameplayModule::Missions) {
            self.missions.advance_all(tick)
        } else {
            Vec::new()
        };
        GameplayTickReport {
            expired_treaties,
            production: economy.production,
            population_needs: economy.population_needs,
            movement,
            logistics,
            combat,
            research,
            missions,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct EconomyTickPlan {
    inventory_updates: BTreeMap<(EntityId, ResourceId), i64>,
    production: Vec<ProductionResult>,
    population_needs: Vec<NeedOutcome>,
}

#[derive(Clone, Debug)]
struct GameplayTickPlan {
    expired_treaties: Vec<u64>,
    economy: EconomyTickPlan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameplayTickReport {
    pub expired_treaties: Vec<u64>,
    pub production: Vec<ProductionResult>,
    pub population_needs: Vec<NeedOutcome>,
    pub movement: Vec<MovementOutcome>,
    pub logistics: Vec<TradeResult>,
    pub combat: Vec<CombatResult>,
    pub research: Vec<ResearchResult>,
    pub missions: Vec<MissionResult>,
}

/// A campaign save combines core simulation data and optional gameplay data.
/// The inner core save retains its own migration/version contract.
pub struct Campaign {
    simulation: Simulation,
    gameplay: GameplayState,
}

impl Campaign {
    pub fn new(simulation: Simulation, gameplay: GameplayState) -> Self {
        Self {
            simulation,
            gameplay,
        }
    }

    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }

    pub fn simulation_mut(&mut self) -> &mut Simulation {
        &mut self.simulation
    }

    pub fn gameplay(&self) -> &GameplayState {
        &self.gameplay
    }

    pub fn gameplay_mut(&mut self) -> &mut GameplayState {
        &mut self.gameplay
    }

    pub fn decision_is_available(
        &mut self,
        catalog: &DecisionCatalog,
        decision_id: &str,
        player_id: moltke_core::PlayerId,
    ) -> Result<bool, DecisionEngineError> {
        DecisionEngine.is_available(
            &mut self.simulation,
            catalog,
            &self.gameplay.decision_history,
            decision_id,
            player_id,
        )
    }

    pub fn execute_decision(
        &mut self,
        catalog: &DecisionCatalog,
        decision_id: &str,
        player_id: moltke_core::PlayerId,
        first_sequence: u64,
    ) -> Result<Vec<QueuedCommand>, DecisionEngineError> {
        DecisionEngine.execute(
            &mut self.simulation,
            catalog,
            &mut self.gameplay.decision_history,
            decision_id,
            player_id,
            first_sequence,
        )
    }

    /// Advances one integrated campaign tick in a fixed order:
    /// 1. Plan fallible gameplay updates without mutating campaign state.
    /// 2. Evaluate event triggers against the current tick and queue openings.
    /// 3. Advance core time and apply all due commands in canonical order.
    /// 4. Commit the prepared gameplay changes for the new tick.
    pub fn advance_tick(
        &mut self,
        event_engine: &EventEngine,
        events: &EventCatalog,
        movement_costs: &BTreeMap<EdgeId, Option<u32>>,
    ) -> Result<CampaignTickReport, CampaignTickError> {
        let current_tick = self.simulation.state().tick();
        let next_tick = Tick(
            current_tick
                .0
                .checked_add(1)
                .ok_or(CampaignTickError::TickOverflow)?,
        );
        let gameplay_plan = self.gameplay.prepare_tick(next_tick)?;
        let event_commands = event_engine.evaluate(&mut self.simulation, events)?;
        let command_outcomes = self.simulation.step()?;
        let gameplay = self.gameplay.apply_tick(
            next_tick,
            gameplay_plan,
            self.simulation.state().map_graph(),
            movement_costs,
        );
        Ok(CampaignTickReport {
            tick: next_tick,
            event_commands,
            command_outcomes,
            gameplay,
        })
    }

    pub fn to_save_json(&self) -> Result<String, CampaignSaveError> {
        self.gameplay
            .validate(self.simulation.state().map_graph())
            .map_err(CampaignSaveError::Gameplay)?;
        let envelope = CampaignSaveEnvelope {
            format_version: CAMPAIGN_SAVE_VERSION,
            _engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            simulation_json: self
                .simulation
                .to_save_json()
                .map_err(CampaignSaveError::Core)?,
            gameplay: self.gameplay.clone(),
        };
        serde_json::to_string_pretty(&envelope).map_err(CampaignSaveError::Json)
    }

    pub fn from_save_json(source: &str) -> Result<Self, CampaignSaveError> {
        let CampaignSaveHeader { format_version } =
            serde_json::from_str(source).map_err(CampaignSaveError::Json)?;
        if format_version != CAMPAIGN_SAVE_VERSION {
            return Err(CampaignSaveError::UnsupportedFormat(format_version));
        }
        let envelope: CampaignSaveEnvelope =
            serde_json::from_str(source).map_err(CampaignSaveError::Json)?;
        let simulation = Simulation::from_save_json(&envelope.simulation_json)
            .map_err(CampaignSaveError::Core)?;
        envelope
            .gameplay
            .validate(simulation.state().map_graph())
            .map_err(CampaignSaveError::Gameplay)?;
        Ok(Self {
            simulation,
            gameplay: envelope.gameplay,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignTickReport {
    pub tick: Tick,
    /// Event openings submitted for this tick before core commands were applied.
    pub event_commands: Vec<QueuedCommand>,
    pub command_outcomes: Vec<CommandOutcome>,
    pub gameplay: GameplayTickReport,
}

#[derive(Debug)]
pub enum CampaignTickError {
    TickOverflow,
    Core(ClockError),
    Events(EventEngineError),
    Gameplay(GameplayError),
}

impl From<ClockError> for CampaignTickError {
    fn from(error: ClockError) -> Self {
        Self::Core(error)
    }
}

impl From<EventEngineError> for CampaignTickError {
    fn from(error: EventEngineError) -> Self {
        Self::Events(error)
    }
}

impl From<GameplayError> for CampaignTickError {
    fn from(error: GameplayError) -> Self {
        Self::Gameplay(error)
    }
}

impl fmt::Display for CampaignTickError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "campaign tick failed: {self:?}")
    }
}

impl std::error::Error for CampaignTickError {}

#[derive(Deserialize)]
struct CampaignSaveHeader {
    format_version: u32,
}

#[derive(Serialize, Deserialize)]
struct CampaignSaveEnvelope {
    format_version: u32,
    #[serde(rename = "engine_version")]
    _engine_version: String,
    simulation_json: String,
    gameplay: GameplayState,
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ResourceId(String);

impl TryFrom<String> for ResourceId {
    type Error = GameplayError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl ResourceId {
    pub fn new(value: impl Into<String>) -> Result<Self, GameplayError> {
        let value = value.into();
        if valid_key(&value) {
            Ok(Self(value))
        } else {
            Err(GameplayError::InvalidIdentifier(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProductionRule {
    pub id: u64,
    pub owner: EntityId,
    pub max_cycles_per_tick: u32,
    pub inputs: BTreeMap<ResourceId, u32>,
    pub outputs: BTreeMap<ResourceId, u32>,
}

impl ProductionRule {
    pub fn validate(&self) -> Result<(), GameplayError> {
        if self.id == 0 || self.max_cycles_per_tick == 0 || self.outputs.is_empty() {
            return Err(GameplayError::InvalidProductionRule(self.id));
        }
        if self.inputs.values().any(|amount| *amount == 0)
            || self.outputs.values().any(|amount| *amount == 0)
        {
            return Err(GameplayError::InvalidProductionRule(self.id));
        }
        for resource in self.inputs.keys().chain(self.outputs.keys()) {
            ResourceId::new(resource.as_str())?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PopulationGroup {
    pub id: EntityId,
    pub inventory_owner: EntityId,
    pub location: moltke_core::NodeId,
    pub size: u64,
    /// Amount required per 1,000 people per gameplay tick.
    pub needs_per_1000: BTreeMap<ResourceId, u32>,
    /// Ideology shares in basis points; total may not exceed 10,000.
    pub ideology_bp: BTreeMap<String, u16>,
}

impl PopulationGroup {
    pub fn validate(&self) -> Result<(), GameplayError> {
        let ideology_total = self
            .ideology_bp
            .values()
            .try_fold(0_u32, |total, value| total.checked_add(u32::from(*value)));
        if self.size == 0
            || self.needs_per_1000.values().any(|amount| *amount == 0)
            || self
                .needs_per_1000
                .keys()
                .any(|key| ResourceId::new(key.as_str()).is_err())
            || self.ideology_bp.keys().any(|key| !valid_key(key))
            || ideology_total.is_none_or(|total| total > 10_000)
        {
            return Err(GameplayError::InvalidPopulation(self.id));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct EconomyState {
    inventory: BTreeMap<EntityId, BTreeMap<ResourceId, i64>>,
    production_rules: BTreeMap<u64, ProductionRule>,
    populations: BTreeMap<EntityId, PopulationGroup>,
}

impl EconomyState {
    pub fn stock(&self, owner: EntityId, resource: &ResourceId) -> i64 {
        self.inventory
            .get(&owner)
            .and_then(|inventory| inventory.get(resource))
            .copied()
            .unwrap_or(0)
    }

    pub fn set_stock(
        &mut self,
        owner: EntityId,
        resource: ResourceId,
        amount: i64,
    ) -> Result<(), GameplayError> {
        if amount < 0 {
            return Err(GameplayError::NegativeStock(owner, resource));
        }
        ResourceId::new(resource.as_str())?;
        self.inventory
            .entry(owner)
            .or_default()
            .insert(resource, amount);
        Ok(())
    }

    pub fn add_production_rule(&mut self, rule: ProductionRule) -> Result<(), GameplayError> {
        rule.validate()?;
        if self.production_rules.contains_key(&rule.id) {
            return Err(GameplayError::DuplicateProductionRule(rule.id));
        }
        self.production_rules.insert(rule.id, rule);
        Ok(())
    }

    pub fn add_population(&mut self, group: PopulationGroup) -> Result<(), GameplayError> {
        group.validate()?;
        if self.populations.contains_key(&group.id) {
            return Err(GameplayError::DuplicatePopulation(group.id));
        }
        self.populations.insert(group.id, group);
        Ok(())
    }

    /// Runs production rules in stable ID order. Each rule computes all stock
    /// deltas before applying them, preventing partial input consumption on an
    /// arithmetic error. All rules are planned before any inventory is changed.
    pub fn run_production(&mut self) -> Result<Vec<ProductionResult>, GameplayError> {
        let plan = self.plan_tick(true, false)?;
        self.commit_inventory_updates(plan.inventory_updates);
        Ok(plan.production)
    }

    /// Consumes each population's needs in stable group/resource order and
    /// reports unmet demand without making inventory negative.
    pub fn consume_population_needs(&mut self) -> Result<Vec<NeedOutcome>, GameplayError> {
        let plan = self.plan_tick(false, true)?;
        self.commit_inventory_updates(plan.inventory_updates);
        Ok(plan.population_needs)
    }

    fn plan_tick(
        &self,
        run_production: bool,
        consume_needs: bool,
    ) -> Result<EconomyTickPlan, GameplayError> {
        let mut plan = EconomyTickPlan::default();
        if run_production {
            plan.production.reserve(self.production_rules.len());
            for rule in self.production_rules.values() {
                let mut cycles = rule.max_cycles_per_tick;
                for (resource, required) in &rule.inputs {
                    let key = (rule.owner, resource.clone());
                    let available = plan
                        .inventory_updates
                        .get(&key)
                        .copied()
                        .or_else(|| self.stock_entry(rule.owner, resource))
                        .unwrap_or(0);
                    let possible =
                        u32::try_from((available / i64::from(*required)).min(i64::from(u32::MAX)))
                            .map_err(|_| GameplayError::ArithmeticOverflow)?;
                    cycles = cycles.min(possible);
                }

                let mut deltas: BTreeMap<ResourceId, i128> = BTreeMap::new();
                for (resource, required) in &rule.inputs {
                    *deltas.entry(resource.clone()).or_default() -=
                        i128::from(*required) * i128::from(cycles);
                }
                for (resource, produced) in &rule.outputs {
                    *deltas.entry(resource.clone()).or_default() +=
                        i128::from(*produced) * i128::from(cycles);
                }

                let mut updated = Vec::with_capacity(deltas.len());
                for (resource, delta) in deltas {
                    let key = (rule.owner, resource.clone());
                    let current = plan
                        .inventory_updates
                        .get(&key)
                        .copied()
                        .or_else(|| self.stock_entry(rule.owner, &resource))
                        .unwrap_or(0);
                    let amount = i128::from(current)
                        .checked_add(delta)
                        .ok_or(GameplayError::ArithmeticOverflow)?;
                    let amount =
                        i64::try_from(amount).map_err(|_| GameplayError::ArithmeticOverflow)?;
                    if amount < 0 {
                        return Err(GameplayError::NegativeStock(rule.owner, resource));
                    }
                    updated.push((key, amount));
                }
                plan.inventory_updates.extend(updated);
                plan.production.push(ProductionResult {
                    rule_id: rule.id,
                    cycles,
                });
            }
        }

        if consume_needs {
            for group in self.populations.values() {
                for (resource, per_1000) in &group.needs_per_1000 {
                    let demand = u128::from(group.size) * u128::from(*per_1000);
                    let requested = i64::try_from(demand.div_ceil(1_000))
                        .map_err(|_| GameplayError::ArithmeticOverflow)?;
                    let key = (group.inventory_owner, resource.clone());
                    let available = plan
                        .inventory_updates
                        .get(&key)
                        .copied()
                        .or_else(|| self.stock_entry(group.inventory_owner, resource))
                        .unwrap_or(0);
                    let consumed = requested.min(available);
                    plan.inventory_updates.insert(key, available - consumed);
                    plan.population_needs.push(NeedOutcome {
                        population_id: group.id,
                        resource: resource.clone(),
                        requested,
                        consumed,
                        unmet: requested - consumed,
                    });
                }
            }
        }
        Ok(plan)
    }

    fn commit_inventory_updates(&mut self, updates: BTreeMap<(EntityId, ResourceId), i64>) {
        for ((owner, resource), amount) in updates {
            self.inventory
                .entry(owner)
                .or_default()
                .insert(resource, amount);
        }
    }

    fn stock_entry(&self, owner: EntityId, resource: &ResourceId) -> Option<i64> {
        self.inventory
            .get(&owner)
            .and_then(|inventory| inventory.get(resource))
            .copied()
    }

    pub fn validate(&self) -> Result<(), GameplayError> {
        for inventory in self.inventory.values() {
            for (resource, amount) in inventory {
                ResourceId::new(resource.as_str())?;
                if *amount < 0 {
                    return Err(GameplayError::InvalidInventory(resource.clone()));
                }
            }
        }
        for (id, rule) in &self.production_rules {
            if *id != rule.id {
                return Err(GameplayError::InvalidProductionRule(*id));
            }
            rule.validate()?;
        }
        for (id, group) in &self.populations {
            if *id != group.id {
                return Err(GameplayError::InvalidPopulation(*id));
            }
            group.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductionResult {
    pub rule_id: u64,
    pub cycles: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NeedOutcome {
    pub population_id: EntityId,
    pub resource: ResourceId,
    pub requested: i64,
    pub consumed: i64,
    pub unmet: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Treaty {
    pub id: u64,
    pub kind: String,
    pub parties: BTreeSet<EntityId>,
    pub signed_at: Tick,
    pub expires_at: Option<Tick>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct War {
    pub id: u64,
    pub casus_belli: String,
    pub attackers: BTreeSet<EntityId>,
    pub defenders: BTreeSet<EntityId>,
    /// Warscore in basis points, bounded to -10,000..=10,000.
    pub warscore_bp: i16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerritoryTransfer {
    pub node: NodeId,
    pub recipient: EntityId,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerritoryOwnership {
    owners: BTreeMap<NodeId, EntityId>,
}

impl TerritoryOwnership {
    pub fn owner(&self, node: NodeId) -> Option<EntityId> {
        self.owners.get(&node).copied()
    }

    pub fn set_owner(&mut self, node: NodeId, owner: EntityId) -> Option<EntityId> {
        self.owners.insert(node, owner)
    }

    pub fn owners(&self) -> &BTreeMap<NodeId, EntityId> {
        &self.owners
    }

    fn validate(&self, graph: &MapGraph) -> Result<(), GameplayError> {
        for node in self.owners.keys() {
            if !graph.nodes().contains_key(node) {
                return Err(GameplayError::UnknownTerritory(*node));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PeaceOffer {
    pub id: u64,
    pub war_id: u64,
    pub proposer: EntityId,
    pub recipient: EntityId,
    pub terms: BTreeMap<String, i64>,
    #[serde(default)]
    pub transfers: Vec<TerritoryTransfer>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiplomacyState {
    relations: BTreeMap<EntityId, BTreeMap<EntityId, i16>>,
    treaties: BTreeMap<u64, Treaty>,
    wars: BTreeMap<u64, War>,
    peace_offers: BTreeMap<u64, PeaceOffer>,
}

impl DiplomacyState {
    pub fn relation(&self, from: EntityId, to: EntityId) -> i16 {
        self.relations
            .get(&from)
            .and_then(|relations| relations.get(&to))
            .copied()
            .unwrap_or(0)
    }

    pub fn set_relation(
        &mut self,
        from: EntityId,
        to: EntityId,
        value: i16,
    ) -> Result<(), GameplayError> {
        if !(-10_000..=10_000).contains(&value) {
            return Err(GameplayError::RelationOutOfRange(value));
        }
        self.relations.entry(from).or_default().insert(to, value);
        Ok(())
    }

    pub fn add_treaty(&mut self, treaty: Treaty) -> Result<(), GameplayError> {
        validate_treaty(&treaty)?;
        if self.treaties.contains_key(&treaty.id) {
            return Err(GameplayError::DuplicateTreaty(treaty.id));
        }
        self.treaties.insert(treaty.id, treaty);
        Ok(())
    }

    pub fn declare_war(&mut self, war: War) -> Result<(), GameplayError> {
        validate_war(&war)?;
        if self.wars.contains_key(&war.id) {
            return Err(GameplayError::DuplicateWar(war.id));
        }
        self.wars.insert(war.id, war);
        Ok(())
    }

    pub fn add_warscore(&mut self, war_id: u64, delta: i16) -> Result<(), GameplayError> {
        let war = self
            .wars
            .get_mut(&war_id)
            .ok_or(GameplayError::UnknownWar(war_id))?;
        war.warscore_bp =
            i16::try_from((i32::from(war.warscore_bp) + i32::from(delta)).clamp(-10_000, 10_000))
                .map_err(|_| GameplayError::ArithmeticOverflow)?;
        Ok(())
    }

    fn is_counterattack(&self, battle: &Battle) -> bool {
        self.wars.get(&battle.war_id).is_some_and(|war| {
            war.defenders.contains(&battle.attacker) || war.attackers.contains(&battle.defender)
        })
    }

    pub fn end_war(&mut self, war_id: u64) -> Result<War, GameplayError> {
        let war = self
            .wars
            .remove(&war_id)
            .ok_or(GameplayError::UnknownWar(war_id))?;
        // Offers for a finished war can no longer be accepted, and keeping them
        // would make the campaign state invalid and block saving.
        self.peace_offers.retain(|_, offer| offer.war_id != war_id);
        Ok(war)
    }

    pub fn propose_peace(&mut self, offer: PeaceOffer) -> Result<(), GameplayError> {
        let Some(war) = self.wars.get(&offer.war_id) else {
            return Err(GameplayError::InvalidPeaceOffer(offer.id));
        };
        if !valid_peace_offer(&offer, war) {
            return Err(GameplayError::InvalidPeaceOffer(offer.id));
        }
        if self.peace_offers.contains_key(&offer.id) {
            return Err(GameplayError::DuplicatePeaceOffer(offer.id));
        }
        self.peace_offers.insert(offer.id, offer);
        Ok(())
    }

    pub fn accept_peace(&mut self, offer_id: u64) -> Result<PeaceOffer, GameplayError> {
        let offer = self
            .peace_offers
            .get(&offer_id)
            .ok_or(GameplayError::UnknownPeaceOffer(offer_id))?;
        if !offer.transfers.is_empty() {
            return Err(GameplayError::TerritoryStateRequired(offer_id));
        }
        let offer = self
            .peace_offers
            .remove(&offer_id)
            .ok_or(GameplayError::UnknownPeaceOffer(offer_id))?;
        self.end_war(offer.war_id)?;
        Ok(offer)
    }

    pub fn accept_peace_with_territories(
        &mut self,
        offer_id: u64,
        territories: &mut TerritoryOwnership,
    ) -> Result<PeaceOffer, GameplayError> {
        let offer = self
            .peace_offers
            .get(&offer_id)
            .ok_or(GameplayError::UnknownPeaceOffer(offer_id))?;
        let war = self
            .wars
            .get(&offer.war_id)
            .ok_or(GameplayError::InvalidPeaceOffer(offer_id))?;
        if !valid_peace_offer(offer, war) {
            return Err(GameplayError::InvalidPeaceOffer(offer_id));
        }

        let mut transfers = offer.transfers.clone();
        transfers.sort_by_key(|transfer| transfer.node);
        for transfer in &transfers {
            let owner = territories
                .owner(transfer.node)
                .ok_or(GameplayError::UnknownTerritory(transfer.node))?;
            if !on_opposite_sides(war, owner, transfer.recipient) {
                return Err(GameplayError::InvalidTerritoryTransfer(transfer.node));
            }
        }

        let offer = self
            .peace_offers
            .remove(&offer_id)
            .ok_or(GameplayError::UnknownPeaceOffer(offer_id))?;
        for transfer in transfers {
            let _ = territories.set_owner(transfer.node, transfer.recipient);
        }
        self.end_war(offer.war_id)?;
        Ok(offer)
    }

    pub fn peace_offers(&self) -> &BTreeMap<u64, PeaceOffer> {
        &self.peace_offers
    }

    pub fn wars(&self) -> &BTreeMap<u64, War> {
        &self.wars
    }

    pub fn treaties(&self) -> &BTreeMap<u64, Treaty> {
        &self.treaties
    }

    pub fn validate(&self) -> Result<(), GameplayError> {
        if self
            .relations
            .values()
            .flat_map(BTreeMap::values)
            .any(|value| !(-10_000..=10_000).contains(value))
        {
            return Err(GameplayError::InvalidDiplomacyState);
        }
        for (id, treaty) in &self.treaties {
            if *id != treaty.id {
                return Err(GameplayError::InvalidTreaty(*id));
            }
            validate_treaty(treaty)?;
        }
        for (id, war) in &self.wars {
            if *id != war.id {
                return Err(GameplayError::InvalidWar(*id));
            }
            validate_war(war)?;
        }
        for (id, offer) in &self.peace_offers {
            let Some(war) = self.wars.get(&offer.war_id) else {
                return Err(GameplayError::InvalidPeaceOffer(*id));
            };
            if *id != offer.id || !valid_peace_offer(offer, war) {
                return Err(GameplayError::InvalidPeaceOffer(*id));
            }
        }
        Ok(())
    }
}

fn validate_treaty(treaty: &Treaty) -> Result<(), GameplayError> {
    if treaty.id == 0
        || !valid_key(&treaty.kind)
        || treaty.parties.len() < 2
        || treaty.expires_at.is_some_and(|end| end < treaty.signed_at)
    {
        return Err(GameplayError::InvalidTreaty(treaty.id));
    }
    Ok(())
}

fn validate_war(war: &War) -> Result<(), GameplayError> {
    if war.id == 0
        || !valid_key(&war.casus_belli)
        || war.attackers.is_empty()
        || war.defenders.is_empty()
        || war
            .attackers
            .iter()
            .any(|party| war.defenders.contains(party))
        || !(-10_000..=10_000).contains(&war.warscore_bp)
    {
        return Err(GameplayError::InvalidWar(war.id));
    }
    Ok(())
}

fn on_same_side(war: &War, first: EntityId, second: EntityId) -> bool {
    (war.attackers.contains(&first) && war.attackers.contains(&second))
        || (war.defenders.contains(&first) && war.defenders.contains(&second))
}

fn on_opposite_sides(war: &War, first: EntityId, second: EntityId) -> bool {
    (war.attackers.contains(&first) && war.defenders.contains(&second))
        || (war.defenders.contains(&first) && war.attackers.contains(&second))
}

fn valid_peace_offer(offer: &PeaceOffer, war: &War) -> bool {
    if offer.id == 0
        || !on_opposite_sides(war, offer.proposer, offer.recipient)
        || offer.terms.is_empty()
        || offer.terms.keys().any(|key| !valid_key(key))
    {
        return false;
    }

    let mut transferred_nodes = BTreeSet::new();
    offer.transfers.iter().all(|transfer| {
        transferred_nodes.insert(transfer.node)
            && on_same_side(war, offer.proposer, transfer.recipient)
    })
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnitStackId(pub u64);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnitStack {
    pub id: UnitStackId,
    pub owner: EntityId,
    pub location: moltke_core::NodeId,
    pub strength: u64,
    pub supply: u32,
    pub movement_per_tick: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnitOrder {
    pub path: Path,
    pub next_edge: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MilitaryState {
    stacks: BTreeMap<UnitStackId, UnitStack>,
    orders: BTreeMap<UnitStackId, UnitOrder>,
}

impl MilitaryState {
    pub fn add_stack(&mut self, stack: UnitStack, graph: &MapGraph) -> Result<(), GameplayError> {
        if stack.id.0 == 0
            || stack.strength == 0
            || stack.movement_per_tick == 0
            || !graph.nodes().contains_key(&stack.location)
        {
            return Err(GameplayError::InvalidUnitStack(stack.id));
        }
        if self.stacks.contains_key(&stack.id) {
            return Err(GameplayError::DuplicateUnitStack(stack.id));
        }
        self.stacks.insert(stack.id, stack);
        Ok(())
    }

    pub fn order_movement(
        &mut self,
        stack_id: UnitStackId,
        path: Path,
        graph: &MapGraph,
    ) -> Result<(), GameplayError> {
        let stack = self
            .stacks
            .get(&stack_id)
            .ok_or(GameplayError::UnknownUnitStack(stack_id))?;
        if path.nodes.first() != Some(&stack.location)
            || path.nodes.len() != path.edges.len() + 1
            || path.edges.is_empty()
        {
            return Err(GameplayError::InvalidUnitPath(stack_id));
        }
        for (index, edge_id) in path.edges.iter().enumerate() {
            let edge = graph
                .edges()
                .get(edge_id)
                .ok_or(GameplayError::InvalidUnitPath(stack_id))?;
            if edge.from != path.nodes[index] || edge.to != path.nodes[index + 1] {
                return Err(GameplayError::InvalidUnitPath(stack_id));
            }
        }
        self.orders
            .insert(stack_id, UnitOrder { path, next_edge: 0 });
        Ok(())
    }

    /// Moves stacks in stable ID order. A blocked or invalidated edge cancels
    /// the remaining order; each traversed edge consumes one supply unit.
    pub fn advance_movement(
        &mut self,
        graph: &MapGraph,
        cost_overrides: &BTreeMap<EdgeId, Option<u32>>,
    ) -> Vec<MovementOutcome> {
        let ids: Vec<_> = self.orders.keys().copied().collect();
        let mut outcomes = Vec::new();
        let mut completed = Vec::new();
        let mut cancelled = Vec::new();
        for id in ids {
            let (Some(stack), Some(order)) = (self.stacks.get_mut(&id), self.orders.get_mut(&id))
            else {
                cancelled.push(id);
                continue;
            };
            let mut points = stack.movement_per_tick;
            let mut traversed = 0_u32;
            while order.next_edge < order.path.edges.len() {
                if stack.supply == 0 {
                    break;
                }
                let edge_id = order.path.edges[order.next_edge];
                let Some(edge) = graph.edges().get(&edge_id) else {
                    cancelled.push(id);
                    break;
                };
                let cost = match cost_overrides.get(&edge_id) {
                    Some(None) => {
                        cancelled.push(id);
                        break;
                    }
                    Some(Some(cost)) => *cost,
                    None => edge.base_cost,
                };
                if edge.from != stack.location || cost == 0 {
                    cancelled.push(id);
                    break;
                }
                if cost > points {
                    break;
                }
                stack.location = edge.to;
                stack.supply -= 1;
                points -= cost;
                order.next_edge += 1;
                traversed += 1;
            }
            if order.next_edge == order.path.edges.len() {
                completed.push(id);
            }
            outcomes.push(MovementOutcome {
                stack_id: id,
                location: stack.location,
                edges_traversed: traversed,
            });
        }
        for id in completed.into_iter().chain(cancelled) {
            self.orders.remove(&id);
        }
        outcomes
    }

    pub fn stacks(&self) -> &BTreeMap<UnitStackId, UnitStack> {
        &self.stacks
    }

    pub fn validate(&self, graph: &MapGraph) -> Result<(), GameplayError> {
        for (id, stack) in &self.stacks {
            if *id != stack.id
                || stack.strength == 0
                || stack.movement_per_tick == 0
                || !graph.nodes().contains_key(&stack.location)
            {
                return Err(GameplayError::InvalidUnitStack(*id));
            }
        }
        for (id, order) in &self.orders {
            let stack = self
                .stacks
                .get(id)
                .ok_or(GameplayError::InvalidUnitStack(*id))?;
            if order.path.nodes.len() != order.path.edges.len() + 1
                || order.next_edge > order.path.edges.len()
                || order.path.nodes.get(order.next_edge) != Some(&stack.location)
            {
                return Err(GameplayError::InvalidUnitPath(*id));
            }
            for (index, edge_id) in order.path.edges.iter().enumerate() {
                let edge = graph
                    .edges()
                    .get(edge_id)
                    .ok_or(GameplayError::InvalidUnitPath(*id))?;
                if edge.from != order.path.nodes[index] || edge.to != order.path.nodes[index + 1] {
                    return Err(GameplayError::InvalidUnitPath(*id));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MovementOutcome {
    pub stack_id: UnitStackId,
    pub location: moltke_core::NodeId,
    pub edges_traversed: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TradeRoute {
    pub id: u64,
    pub from_owner: EntityId,
    pub to_owner: EntityId,
    pub resource: ResourceId,
    pub amount: i64,
    pub path: Path,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogisticsState {
    routes: BTreeMap<u64, TradeRoute>,
    #[serde(default)]
    edge_capacity_per_tick: BTreeMap<EdgeId, i64>,
}

impl LogisticsState {
    pub fn add_route(&mut self, route: TradeRoute, graph: &MapGraph) -> Result<(), GameplayError> {
        if route.id == 0
            || route.amount <= 0
            || route.from_owner == route.to_owner
            || route.path.nodes.is_empty()
            || route.path.nodes.len() != route.path.edges.len() + 1
            || !route
                .path
                .nodes
                .iter()
                .all(|node| graph.nodes().contains_key(node))
        {
            return Err(GameplayError::InvalidTradeRoute(route.id));
        }
        for (index, edge_id) in route.path.edges.iter().enumerate() {
            let edge = graph
                .edges()
                .get(edge_id)
                .ok_or(GameplayError::InvalidTradeRoute(route.id))?;
            if edge.from != route.path.nodes[index] || edge.to != route.path.nodes[index + 1] {
                return Err(GameplayError::InvalidTradeRoute(route.id));
            }
        }
        if self.routes.contains_key(&route.id) {
            return Err(GameplayError::DuplicateTradeRoute(route.id));
        }
        self.routes.insert(route.id, route);
        Ok(())
    }

    pub fn routes(&self) -> &BTreeMap<u64, TradeRoute> {
        &self.routes
    }

    /// Sets the shared amount of resource that can pass through an edge per
    /// tick. Capacity is consumed by routes in stable route-ID order. Edges
    /// without an explicit capacity remain unbounded; setting capacity to zero
    /// closes that edge to trade until it is changed or cleared.
    pub fn set_edge_capacity(
        &mut self,
        edge_id: EdgeId,
        capacity_per_tick: i64,
    ) -> Result<(), GameplayError> {
        if capacity_per_tick < 0 {
            return Err(GameplayError::InvalidEdgeCapacity {
                edge_id,
                capacity_per_tick,
            });
        }
        self.edge_capacity_per_tick
            .insert(edge_id, capacity_per_tick);
        Ok(())
    }

    pub fn clear_edge_capacity(&mut self, edge_id: EdgeId) -> Option<i64> {
        self.edge_capacity_per_tick.remove(&edge_id)
    }

    pub fn edge_capacities(&self) -> &BTreeMap<EdgeId, i64> {
        &self.edge_capacity_per_tick
    }

    pub fn advance_routes(&mut self, economy: &mut EconomyState) -> Vec<TradeResult> {
        let mut results = Vec::with_capacity(self.routes.len());
        let mut remaining_capacity = self.edge_capacity_per_tick.clone();
        for route in self.routes.values() {
            let available = economy.stock(route.from_owner, &route.resource);
            let mut edge_use_counts = BTreeMap::<EdgeId, u32>::new();
            for edge_id in &route.path.edges {
                *edge_use_counts.entry(*edge_id).or_default() += 1;
            }
            let route_capacity = edge_use_counts
                .iter()
                .map(|(edge_id, count)| {
                    remaining_capacity
                        .get(edge_id)
                        .copied()
                        .unwrap_or(i64::MAX)
                        .max(0)
                        / i64::from(*count)
                })
                .min()
                .unwrap_or(i64::MAX);
            let destination_stock = economy.stock(route.to_owner, &route.resource);
            // Stocks are never negative, so this is the room left before the
            // destination counter would overflow.
            let destination_room = i64::MAX - destination_stock;
            let delivered = route
                .amount
                .min(available)
                .min(route_capacity)
                .min(destination_room);
            if delivered > 0 {
                economy
                    .inventory
                    .entry(route.from_owner)
                    .or_default()
                    .insert(route.resource.clone(), available - delivered);
                economy
                    .inventory
                    .entry(route.to_owner)
                    .or_default()
                    .insert(route.resource.clone(), destination_stock + delivered);
                for (edge_id, count) in &edge_use_counts {
                    if let Some(capacity) = remaining_capacity.get_mut(edge_id) {
                        *capacity -= delivered * i64::from(*count);
                    }
                }
            }
            results.push(TradeResult {
                route_id: route.id,
                delivered,
                source_remaining: available - delivered,
            });
        }
        results
    }

    pub fn validate(&self, graph: &MapGraph) -> Result<(), GameplayError> {
        for (id, route) in &self.routes {
            if *id != route.id {
                return Err(GameplayError::InvalidTradeRoute(*id));
            }
            let mut copy = LogisticsState::default();
            copy.add_route(route.clone(), graph)
                .map_err(|_| GameplayError::InvalidTradeRoute(route.id))?;
        }
        for (edge_id, capacity) in &self.edge_capacity_per_tick {
            if *capacity < 0 || !graph.edges().contains_key(edge_id) {
                return Err(GameplayError::InvalidEdgeCapacity {
                    edge_id: *edge_id,
                    capacity_per_tick: *capacity,
                });
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TradeResult {
    pub route_id: u64,
    pub delivered: i64,
    pub source_remaining: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Battle {
    pub id: u64,
    pub war_id: u64,
    pub location: moltke_core::NodeId,
    pub attacker: EntityId,
    pub defender: EntityId,
    pub attacker_strength: i64,
    pub defender_strength: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CombatState {
    battles: BTreeMap<u64, Battle>,
}

impl CombatState {
    pub fn add_battle(&mut self, battle: Battle, graph: &MapGraph) -> Result<(), GameplayError> {
        if battle.id == 0
            || battle.war_id == 0
            || battle.attacker == battle.defender
            || battle.attacker_strength <= 0
            || battle.defender_strength <= 0
            || !graph.nodes().contains_key(&battle.location)
        {
            return Err(GameplayError::InvalidBattle(battle.id));
        }
        if self.battles.contains_key(&battle.id) {
            return Err(GameplayError::DuplicateBattle(battle.id));
        }
        self.battles.insert(battle.id, battle);
        Ok(())
    }

    pub fn battles(&self) -> &BTreeMap<u64, Battle> {
        &self.battles
    }

    pub fn resolve_battles(&mut self, diplomacy: &mut DiplomacyState) -> Vec<CombatResult> {
        let ids: Vec<_> = self.battles.keys().copied().collect();
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let battle = self.battles.remove(&id).expect("battle id from map");
            // Both sides lose the same amount: a * b / (a + b).
            let attacker_strength = i128::from(battle.attacker_strength.max(1));
            let defender_strength = i128::from(battle.defender_strength.max(1));
            let losses = i64::try_from(
                attacker_strength * defender_strength / (attacker_strength + defender_strength),
            )
            .unwrap_or(i64::MAX);
            let attacker_remaining = battle.attacker_strength.saturating_sub(losses);
            let defender_remaining = battle.defender_strength.saturating_sub(losses);
            let attacker_won = attacker_remaining > defender_remaining;
            let warscore_delta = i16::try_from(
                (battle
                    .attacker_strength
                    .abs_diff(battle.defender_strength)
                    .min(10_000)) as i64
                    / 100,
            )
            .unwrap_or(100);
            // Warscore counts for the side that started the war, which is not
            // always the side attacking in this battle.
            let war_attackers_won = if diplomacy.is_counterattack(&battle) {
                !attacker_won
            } else {
                attacker_won
            };
            let delta = if war_attackers_won {
                warscore_delta.max(1)
            } else {
                -warscore_delta.max(1)
            };
            let _ = diplomacy.add_warscore(battle.war_id, delta);
            results.push(CombatResult {
                battle_id: battle.id,
                attacker_remaining,
                defender_remaining,
                attacker_won,
            });
        }
        results
    }

    pub fn validate(&self, graph: &MapGraph) -> Result<(), GameplayError> {
        for (id, battle) in &self.battles {
            if *id != battle.id
                || battle.attacker_strength <= 0
                || battle.defender_strength <= 0
                || !graph.nodes().contains_key(&battle.location)
            {
                return Err(GameplayError::InvalidBattle(*id));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CombatResult {
    pub battle_id: u64,
    pub attacker_remaining: i64,
    pub defender_remaining: i64,
    pub attacker_won: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Technology {
    pub id: String,
    pub owner: EntityId,
    pub prerequisites: BTreeSet<String>,
    pub progress: u64,
    pub required_progress: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResearchState {
    technologies: BTreeMap<String, Technology>,
    completed: BTreeMap<EntityId, BTreeSet<String>>,
    research_points_per_tick: BTreeMap<EntityId, u64>,
}

impl ResearchState {
    pub fn add_technology(&mut self, technology: Technology) -> Result<(), GameplayError> {
        if !valid_key(&technology.id)
            || technology.required_progress == 0
            || technology.prerequisites.contains(&technology.id)
        {
            return Err(GameplayError::InvalidTechnology(technology.id));
        }
        if self.technologies.contains_key(&technology.id) {
            return Err(GameplayError::DuplicateTechnology(technology.id));
        }
        self.technologies.insert(technology.id.clone(), technology);
        Ok(())
    }

    pub fn set_research_points(&mut self, owner: EntityId, points: u64) {
        self.research_points_per_tick.insert(owner, points);
    }

    pub fn complete(&self, owner: EntityId, technology: &str) -> bool {
        self.completed
            .get(&owner)
            .is_some_and(|items| items.contains(technology))
    }

    pub fn advance_all(&mut self) -> Vec<ResearchResult> {
        let ids: Vec<_> = self.technologies.keys().cloned().collect();
        let completed_snapshot = self.completed.clone();
        let mut results = Vec::new();
        for id in ids {
            let completed_before = self
                .technologies
                .get(&id)
                .and_then(|tech| {
                    completed_snapshot
                        .get(&tech.owner)
                        .filter(|set| set.contains(&id))
                })
                .is_some();
            if completed_before {
                continue;
            }
            let owner = self.technologies[&id].owner;
            let prerequisites_met = self
                .technologies
                .get(&id)
                .map(|tech| {
                    tech.prerequisites.iter().all(|required| {
                        completed_snapshot
                            .get(&owner)
                            .is_some_and(|set| set.contains(required))
                    })
                })
                .unwrap_or(false);
            if !prerequisites_met {
                continue;
            }
            let points = self
                .research_points_per_tick
                .get(&owner)
                .copied()
                .unwrap_or(0);
            let tech = self
                .technologies
                .get_mut(&id)
                .expect("technology id from map");
            if points == 0 {
                results.push(ResearchResult {
                    technology_id: id.clone(),
                    owner,
                    progress: tech.progress,
                    completed: false,
                });
                continue;
            }
            tech.progress = tech.progress.saturating_add(points);
            let completed = tech.progress >= tech.required_progress;
            if completed {
                self.completed.entry(owner).or_default().insert(id.clone());
            }
            results.push(ResearchResult {
                technology_id: id,
                owner,
                progress: tech.progress,
                completed,
            });
        }
        results
    }

    pub fn validate(&self) -> Result<(), GameplayError> {
        for (id, tech) in &self.technologies {
            if *id != tech.id
                || !valid_key(&tech.id)
                || tech.required_progress == 0
                || tech.prerequisites.contains(&tech.id)
            {
                return Err(GameplayError::InvalidTechnology(tech.id.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResearchResult {
    pub technology_id: String,
    pub owner: EntityId,
    pub progress: u64,
    pub completed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Mission {
    pub id: String,
    pub owner: EntityId,
    pub progress: u64,
    pub required_progress: u64,
    pub expires_at: Option<Tick>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MissionState {
    missions: BTreeMap<String, Mission>,
    progress_per_tick: BTreeMap<EntityId, u64>,
}

impl MissionState {
    pub fn add_mission(&mut self, mission: Mission) -> Result<(), GameplayError> {
        if !valid_key(&mission.id) || mission.required_progress == 0 {
            return Err(GameplayError::InvalidMission(mission.id));
        }
        if self.missions.contains_key(&mission.id) {
            return Err(GameplayError::DuplicateMission(mission.id));
        }
        self.missions.insert(mission.id.clone(), mission);
        Ok(())
    }

    pub fn set_progress_per_tick(&mut self, owner: EntityId, progress: u64) {
        self.progress_per_tick.insert(owner, progress);
    }

    pub fn advance_all(&mut self, tick: Tick) -> Vec<MissionResult> {
        let ids: Vec<_> = self.missions.keys().cloned().collect();
        let mut results = Vec::new();
        let mut expired = Vec::new();
        for id in ids {
            let mission = self.missions.get_mut(&id).expect("mission id from map");
            if mission.expires_at.is_some_and(|expires| expires <= tick) {
                expired.push(id.clone());
                continue;
            }
            // Completion is reported once, like finished research.
            if mission.progress >= mission.required_progress {
                continue;
            }
            let progress = self
                .progress_per_tick
                .get(&mission.owner)
                .copied()
                .unwrap_or(0);
            mission.progress = mission.progress.saturating_add(progress);
            let completed = mission.progress >= mission.required_progress;
            results.push(MissionResult {
                mission_id: id,
                owner: mission.owner,
                progress: mission.progress,
                completed,
            });
        }
        for id in expired {
            self.missions.remove(&id);
        }
        results
    }

    pub fn missions(&self) -> &BTreeMap<String, Mission> {
        &self.missions
    }

    pub fn validate(&self) -> Result<(), GameplayError> {
        for (id, mission) in &self.missions {
            if *id != mission.id || !valid_key(&mission.id) || mission.required_progress == 0 {
                return Err(GameplayError::InvalidMission(mission.id.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MissionResult {
    pub mission_id: String,
    pub owner: EntityId,
    pub progress: u64,
    pub completed: bool,
}

#[derive(Debug)]
pub enum CampaignSaveError {
    Json(serde_json::Error),
    Core(moltke_core::SaveError),
    Gameplay(GameplayError),
    UnsupportedFormat(u32),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameplayError {
    InvalidIdentifier(String),
    ArithmeticOverflow,
    InvalidProductionRule(u64),
    DuplicateProductionRule(u64),
    InvalidPopulation(EntityId),
    DuplicatePopulation(EntityId),
    NegativeStock(EntityId, ResourceId),
    InvalidInventory(ResourceId),
    RelationOutOfRange(i16),
    InvalidDiplomacyState,
    InvalidTreaty(u64),
    DuplicateTreaty(u64),
    InvalidWar(u64),
    DuplicateWar(u64),
    UnknownWar(u64),
    InvalidPeaceOffer(u64),
    DuplicatePeaceOffer(u64),
    UnknownPeaceOffer(u64),
    TerritoryStateRequired(u64),
    UnknownTerritory(NodeId),
    InvalidTerritoryTransfer(NodeId),
    InvalidUnitStack(UnitStackId),
    DuplicateUnitStack(UnitStackId),
    UnknownUnitStack(UnitStackId),
    InvalidUnitPath(UnitStackId),
    InvalidTradeRoute(u64),
    DuplicateTradeRoute(u64),
    InvalidEdgeCapacity {
        edge_id: EdgeId,
        capacity_per_tick: i64,
    },
    InvalidBattle(u64),
    DuplicateBattle(u64),
    InvalidTechnology(String),
    DuplicateTechnology(String),
    InvalidMission(String),
    DuplicateMission(String),
}

fn valid_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
        })
}

impl fmt::Display for GameplayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid gameplay state: {self:?}")
    }
}

impl std::error::Error for GameplayError {}

impl fmt::Display for CampaignSaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "campaign JSON error: {error}"),
            Self::Core(error) => write!(formatter, "core save error: {error}"),
            Self::Gameplay(error) => write!(formatter, "gameplay save error: {error}"),
            Self::UnsupportedFormat(version) => {
                write!(formatter, "unsupported campaign save format {version}")
            }
        }
    }
}

impl std::error::Error for CampaignSaveError {}

#[cfg(test)]
mod tests {
    use super::*;
    use moltke_core::{EventId, PlayerId, TriggerExpr};
    use moltke_events::{DecisionDefinition, EventDefinition, EventOption};

    fn war(id: u64) -> War {
        War {
            id,
            casus_belli: "border".to_owned(),
            attackers: BTreeSet::from([EntityId(1)]),
            defenders: BTreeSet::from([EntityId(2)]),
            warscore_bp: 0,
        }
    }

    fn offer(id: u64, war_id: u64) -> PeaceOffer {
        PeaceOffer {
            id,
            war_id,
            proposer: EntityId(1),
            recipient: EntityId(2),
            terms: BTreeMap::from([("gold".to_owned(), 1)]),
            transfers: Vec::new(),
        }
    }

    fn single_node_graph() -> MapGraph {
        let mut graph = MapGraph::default();
        graph
            .add_node(moltke_core::MapNode {
                id: NodeId(1),
                key: "field".to_owned(),
                position: None,
                tags: BTreeSet::new(),
            })
            .expect("valid node");
        graph
    }

    fn battle(attacker: u64, defender: u64, strengths: (i64, i64)) -> Battle {
        Battle {
            id: 1,
            war_id: 7,
            location: NodeId(1),
            attacker: EntityId(attacker),
            defender: EntityId(defender),
            attacker_strength: strengths.0,
            defender_strength: strengths.1,
        }
    }

    #[test]
    fn ending_a_war_drops_its_offers_so_the_campaign_can_still_be_saved() {
        let endings: [fn(&mut GameplayState); 3] = [
            |state| drop(state.diplomacy.end_war(7).expect("war ends")),
            |state| drop(state.diplomacy.accept_peace(1).expect("peace")),
            |state| drop(state.accept_peace(1).expect("peace")),
        ];
        for end in endings {
            let mut gameplay = GameplayState::default();
            for id in [7, 8] {
                gameplay.diplomacy.declare_war(war(id)).expect("war");
            }
            for (id, war_id) in [(1, 7), (2, 7), (3, 8)] {
                gameplay
                    .diplomacy
                    .propose_peace(offer(id, war_id))
                    .expect("offer");
            }
            end(&mut gameplay);
            assert_eq!(
                gameplay.diplomacy.peace_offers().keys().collect::<Vec<_>>(),
                [&3]
            );
            Campaign::new(Simulation::new(1), gameplay)
                .to_save_json()
                .expect("campaign stays saveable");
        }
    }

    #[test]
    fn warscore_follows_the_winner_when_the_defenders_counterattack() {
        let graph = single_node_graph();
        for (attacker, defender, expected) in [(1, 2, 5), (2, 1, -5)] {
            let mut diplomacy = DiplomacyState::default();
            diplomacy.declare_war(war(7)).expect("war");
            let mut combat = CombatState::default();
            combat
                .add_battle(battle(attacker, defender, (1_000, 500)), &graph)
                .expect("battle");
            assert!(combat.resolve_battles(&mut diplomacy)[0].attacker_won);
            assert_eq!(diplomacy.wars()[&7].warscore_bp, expected);
        }
    }

    #[test]
    fn very_large_battles_do_not_overflow() {
        let mut combat = CombatState::default();
        combat
            .add_battle(
                battle(1, 2, (6_000_000_000, 6_000_000_000)),
                &single_node_graph(),
            )
            .expect("battle");
        let result = combat
            .resolve_battles(&mut DiplomacyState::default())
            .remove(0);
        assert_eq!(result.attacker_remaining, 3_000_000_000);
        assert_eq!(result.defender_remaining, 3_000_000_000);
    }

    #[test]
    fn trade_into_a_full_stock_is_reported_and_loses_nothing() {
        let grain = ResourceId::new("grain").expect("valid resource ID");
        let mut economy = EconomyState::default();
        for (owner, amount) in [(1, 10), (2, i64::MAX - 4)] {
            economy
                .set_stock(EntityId(owner), grain.clone(), amount)
                .expect("stock");
        }
        let mut logistics = LogisticsState::default();
        logistics
            .add_route(
                TradeRoute {
                    id: 1,
                    from_owner: EntityId(1),
                    to_owner: EntityId(2),
                    resource: grain.clone(),
                    amount: 10,
                    path: Path {
                        nodes: vec![NodeId(1)],
                        edges: Vec::new(),
                        total_cost: 0,
                    },
                },
                &single_node_graph(),
            )
            .expect("route");
        assert_eq!(
            logistics.advance_routes(&mut economy),
            [TradeResult {
                route_id: 1,
                delivered: 4,
                source_remaining: 6,
            }]
        );
        assert_eq!(logistics.advance_routes(&mut economy)[0].delivered, 0);
        assert_eq!(economy.stock(EntityId(1), &grain), 6);
    }

    #[test]
    fn finished_missions_are_reported_only_once() {
        let mut missions = MissionState::default();
        missions
            .add_mission(Mission {
                id: "unite".to_owned(),
                owner: EntityId(1),
                progress: 0,
                required_progress: 2,
                expires_at: None,
            })
            .expect("mission");
        missions.set_progress_per_tick(EntityId(1), 1);
        let completions = (1..=5)
            .flat_map(|tick| missions.advance_all(Tick(tick)))
            .filter(|result| result.completed)
            .count();
        assert_eq!(completions, 1);
    }

    #[test]
    fn failed_production_plan_does_not_commit_earlier_rules() {
        let owner = EntityId(1);
        let grain = ResourceId::new("grain").expect("valid resource id");
        let wealth = ResourceId::new("wealth").expect("valid resource id");
        let mut economy = EconomyState::default();
        economy
            .set_stock(owner, wealth.clone(), i64::MAX)
            .expect("valid initial stock");
        economy
            .add_production_rule(ProductionRule {
                id: 1,
                owner,
                max_cycles_per_tick: 1,
                inputs: BTreeMap::new(),
                outputs: BTreeMap::from([(grain.clone(), 1)]),
            })
            .expect("valid first rule");
        economy
            .add_production_rule(ProductionRule {
                id: 2,
                owner,
                max_cycles_per_tick: 1,
                inputs: BTreeMap::new(),
                outputs: BTreeMap::from([(wealth.clone(), 1)]),
            })
            .expect("valid overflowing rule");

        assert!(matches!(
            economy.run_production(),
            Err(GameplayError::ArithmeticOverflow)
        ));
        assert_eq!(economy.stock(owner, &grain), 0);
        assert_eq!(economy.stock(owner, &wealth), i64::MAX);
    }

    #[test]
    fn campaign_tick_runs_events_core_and_gameplay_in_order() {
        let owner = EntityId(1);
        let grain = ResourceId::new("grain").expect("valid resource id");
        let bread = ResourceId::new("bread").expect("valid resource id");
        let mut gameplay = GameplayState::default();
        gameplay.enable(GameplayModule::Economy);
        gameplay.enable(GameplayModule::Population);
        gameplay
            .economy
            .set_stock(owner, grain.clone(), 1)
            .expect("valid initial stock");
        gameplay
            .economy
            .add_production_rule(ProductionRule {
                id: 1,
                owner,
                max_cycles_per_tick: 1,
                inputs: BTreeMap::from([(grain.clone(), 1)]),
                outputs: BTreeMap::from([(bread.clone(), 2)]),
            })
            .expect("valid production rule");
        gameplay
            .economy
            .add_population(PopulationGroup {
                id: EntityId(2),
                inventory_owner: owner,
                location: moltke_core::NodeId(1),
                size: 1_000,
                needs_per_1000: BTreeMap::from([(bread.clone(), 1)]),
                ideology_bp: BTreeMap::new(),
            })
            .expect("valid population");

        let event_id = EventId::new("market_opened").expect("valid event id");
        let mut catalog = EventCatalog::default();
        catalog
            .insert(EventDefinition {
                id: event_id,
                recipient: PlayerId(1),
                trigger: TriggerExpr::Always,
                on_action: None,
                once: true,
                cooldown_ticks: None,
                mean_time_to_happen_ticks: None,
                options: vec![EventOption {
                    id: "accept".to_owned(),
                    localization_key: "event.market.accept".to_owned(),
                    effects: Vec::new(),
                }],
            })
            .expect("valid event definition");

        let mut campaign = Campaign::new(Simulation::new(7), gameplay);
        let report = campaign
            .advance_tick(&EventEngine, &catalog, &BTreeMap::new())
            .expect("tick should advance");

        assert_eq!(report.tick, Tick(1));
        assert_eq!(report.event_commands.len(), 1);
        assert_eq!(report.command_outcomes.len(), 1);
        assert!(report.command_outcomes[0].result.is_ok());
        assert_eq!(
            campaign
                .simulation()
                .state()
                .event_runtime()
                .pending()
                .len(),
            1
        );
        assert_eq!(campaign.gameplay().economy.stock(owner, &grain), 0);
        assert_eq!(campaign.gameplay().economy.stock(owner, &bread), 1);
        assert_eq!(report.gameplay.production[0].cycles, 1);
        assert_eq!(report.gameplay.population_needs[0].consumed, 1);
    }

    #[test]
    fn logistics_route_moves_only_available_stock() {
        use moltke_core::{EdgeId, MapEdge, MapNode, NodeId};

        let mut graph = MapGraph::default();
        let from = NodeId(1);
        let to = NodeId(2);
        graph
            .add_node(MapNode {
                id: from,
                key: "source".to_owned(),
                position: None,
                tags: BTreeSet::new(),
            })
            .expect("source node");
        graph
            .add_node(MapNode {
                id: to,
                key: "destination".to_owned(),
                position: None,
                tags: BTreeSet::new(),
            })
            .expect("destination node");
        graph
            .add_edge(MapEdge {
                id: EdgeId(1),
                from,
                to,
                base_cost: 1,
                tags: BTreeSet::new(),
            })
            .expect("route edge");

        let grain = ResourceId::new("grain").expect("valid resource");
        let source = EntityId(10);
        let destination = EntityId(11);
        let mut economy = EconomyState::default();
        economy
            .set_stock(source, grain.clone(), 3)
            .expect("source stock");
        let mut logistics = LogisticsState::default();
        logistics
            .add_route(
                TradeRoute {
                    id: 1,
                    from_owner: source,
                    to_owner: destination,
                    resource: grain.clone(),
                    amount: 5,
                    path: Path {
                        nodes: vec![from, to],
                        edges: vec![EdgeId(1)],
                        total_cost: 1,
                    },
                },
                &graph,
            )
            .expect("valid route");

        let results = logistics.advance_routes(&mut economy);
        assert_eq!(results[0].delivered, 3);
        assert_eq!(economy.stock(source, &grain), 0);
        assert_eq!(economy.stock(destination, &grain), 3);
    }

    #[test]
    fn trade_routes_share_dynamic_edge_capacity_in_stable_order() {
        use moltke_core::{EdgeId, MapEdge, MapNode, NodeId};

        let mut graph = MapGraph::default();
        let from = NodeId(1);
        let to = NodeId(2);
        graph
            .add_node(MapNode {
                id: from,
                key: "source".to_owned(),
                position: None,
                tags: BTreeSet::new(),
            })
            .expect("source node");
        graph
            .add_node(MapNode {
                id: to,
                key: "destination".to_owned(),
                position: None,
                tags: BTreeSet::new(),
            })
            .expect("destination node");
        let edge_id = EdgeId(1);
        graph
            .add_edge(MapEdge {
                id: edge_id,
                from,
                to,
                base_cost: 1,
                tags: BTreeSet::new(),
            })
            .expect("route edge");

        let grain = ResourceId::new("grain").expect("valid resource");
        let source = EntityId(10);
        let first_destination = EntityId(11);
        let second_destination = EntityId(12);
        let mut economy = EconomyState::default();
        economy
            .set_stock(source, grain.clone(), 10)
            .expect("source stock");
        let path = Path {
            nodes: vec![from, to],
            edges: vec![edge_id],
            total_cost: 1,
        };
        let mut logistics = LogisticsState::default();
        for (id, destination) in [(1, first_destination), (2, second_destination)] {
            logistics
                .add_route(
                    TradeRoute {
                        id,
                        from_owner: source,
                        to_owner: destination,
                        resource: grain.clone(),
                        amount: 5,
                        path: path.clone(),
                    },
                    &graph,
                )
                .expect("valid trade route");
        }
        logistics
            .set_edge_capacity(edge_id, 2)
            .expect("valid capacity");

        let first_tick = logistics.advance_routes(&mut economy);
        assert_eq!(
            first_tick
                .iter()
                .map(|result| result.delivered)
                .collect::<Vec<_>>(),
            [2, 0]
        );
        assert_eq!(economy.stock(first_destination, &grain), 2);
        assert_eq!(economy.stock(second_destination, &grain), 0);
        assert_eq!(economy.stock(source, &grain), 8);

        logistics
            .set_edge_capacity(edge_id, 5)
            .expect("capacity can change between ticks");
        let second_tick = logistics.advance_routes(&mut economy);
        assert_eq!(
            second_tick
                .iter()
                .map(|result| result.delivered)
                .collect::<Vec<_>>(),
            [5, 0]
        );
        assert_eq!(economy.stock(first_destination, &grain), 7);
        assert_eq!(economy.stock(source, &grain), 3);
        logistics.validate(&graph).expect("valid capacity edge");
    }

    #[test]
    fn logistics_rejects_negative_or_unknown_edge_capacity() {
        use moltke_core::EdgeId;

        let mut logistics = LogisticsState::default();
        assert!(matches!(
            logistics.set_edge_capacity(EdgeId(1), -1),
            Err(GameplayError::InvalidEdgeCapacity { .. })
        ));
        logistics
            .set_edge_capacity(EdgeId(1), 0)
            .expect("zero closes an edge");
        assert!(matches!(
            logistics.validate(&MapGraph::default()),
            Err(GameplayError::InvalidEdgeCapacity { .. })
        ));
    }

    #[test]
    fn research_requires_prerequisites_and_missions_can_complete() {
        let owner = EntityId(1);
        let mut research = ResearchState::default();
        research
            .add_technology(Technology {
                id: "ironworks".to_owned(),
                owner,
                prerequisites: BTreeSet::new(),
                progress: 0,
                required_progress: 10,
            })
            .expect("base technology");
        research
            .add_technology(Technology {
                id: "railways".to_owned(),
                owner,
                prerequisites: BTreeSet::from(["ironworks".to_owned()]),
                progress: 0,
                required_progress: 10,
            })
            .expect("dependent technology");
        research.set_research_points(owner, 10);
        let first = research.advance_all();
        assert_eq!(first.len(), 1);
        assert!(research.complete(owner, "ironworks"));
        assert!(!research.complete(owner, "railways"));
        let second = research.advance_all();
        assert!(
            second
                .iter()
                .any(|result| result.completed && result.technology_id == "railways")
        );

        let mut missions = MissionState::default();
        missions
            .add_mission(Mission {
                id: "secure_supply".to_owned(),
                owner,
                progress: 0,
                required_progress: 2,
                expires_at: Some(Tick(100)),
            })
            .expect("valid mission");
        missions.set_progress_per_tick(owner, 2);
        let results = missions.advance_all(Tick(1));
        assert!(results[0].completed);
    }

    #[test]
    fn peace_offer_closes_war_when_accepted() {
        let mut diplomacy = DiplomacyState::default();
        diplomacy
            .declare_war(War {
                id: 7,
                casus_belli: "border_dispute".to_owned(),
                attackers: BTreeSet::from([EntityId(1)]),
                defenders: BTreeSet::from([EntityId(2)]),
                warscore_bp: 100,
            })
            .expect("valid war");
        diplomacy
            .propose_peace(PeaceOffer {
                id: 3,
                war_id: 7,
                proposer: EntityId(1),
                recipient: EntityId(2),
                terms: BTreeMap::from([("white_peace".to_owned(), 1)]),
                transfers: Vec::new(),
            })
            .expect("valid peace offer");
        assert_eq!(diplomacy.accept_peace(3).expect("accepted offer").war_id, 7);
        assert!(diplomacy.wars().is_empty());
    }

    #[test]
    fn territorial_peace_validates_every_transfer_before_committing() {
        let attacker = EntityId(1);
        let defender = EntityId(2);
        let mut gameplay = GameplayState::default();
        gameplay
            .diplomacy
            .declare_war(War {
                id: 8,
                casus_belli: "border_dispute".to_owned(),
                attackers: BTreeSet::from([attacker]),
                defenders: BTreeSet::from([defender]),
                warscore_bp: 500,
            })
            .expect("valid war");
        let _ = gameplay.territories.set_owner(NodeId(10), defender);
        gameplay
            .diplomacy
            .propose_peace(PeaceOffer {
                id: 9,
                war_id: 8,
                proposer: attacker,
                recipient: defender,
                terms: BTreeMap::from([("cede_territory".to_owned(), 1)]),
                transfers: vec![
                    TerritoryTransfer {
                        node: NodeId(10),
                        recipient: attacker,
                    },
                    TerritoryTransfer {
                        node: NodeId(11),
                        recipient: attacker,
                    },
                ],
            })
            .expect("valid peace offer");

        assert_eq!(
            gameplay.diplomacy.accept_peace(9),
            Err(GameplayError::TerritoryStateRequired(9))
        );
        assert_eq!(
            gameplay.accept_peace(9),
            Err(GameplayError::UnknownTerritory(NodeId(11)))
        );
        assert_eq!(gameplay.territories.owner(NodeId(10)), Some(defender));
        assert!(gameplay.diplomacy.wars().contains_key(&8));
        assert!(gameplay.diplomacy.peace_offers().contains_key(&9));

        let _ = gameplay.territories.set_owner(NodeId(11), attacker);
        assert_eq!(
            gameplay.accept_peace(9),
            Err(GameplayError::InvalidTerritoryTransfer(NodeId(11)))
        );
        assert_eq!(gameplay.territories.owner(NodeId(10)), Some(defender));
        assert!(gameplay.diplomacy.wars().contains_key(&8));

        let _ = gameplay.territories.set_owner(NodeId(11), defender);
        gameplay.accept_peace(9).expect("all terms accepted");
        assert_eq!(gameplay.territories.owner(NodeId(10)), Some(attacker));
        assert_eq!(gameplay.territories.owner(NodeId(11)), Some(attacker));
        assert!(gameplay.diplomacy.wars().is_empty());
        assert!(gameplay.diplomacy.peace_offers().is_empty());
        let encoded = serde_json::to_string(&gameplay.territories).expect("serialize ownership");
        let decoded: TerritoryOwnership =
            serde_json::from_str(&encoded).expect("deserialize ownership");
        assert_eq!(decoded, gameplay.territories);
    }

    #[test]
    fn campaign_save_round_trips_core_and_enabled_gameplay_state() {
        let first = EntityId(1);
        let second = EntityId(2);
        let mut gameplay = GameplayState::default();
        gameplay.enable(GameplayModule::Diplomacy);
        gameplay
            .diplomacy
            .set_relation(first, second, 750)
            .expect("valid relation");
        gameplay
            .diplomacy
            .declare_war(War {
                id: 8,
                casus_belli: "resource_dispute".to_owned(),
                attackers: BTreeSet::from([first]),
                defenders: BTreeSet::from([second]),
                warscore_bp: -125,
            })
            .expect("valid war");
        gameplay
            .economy
            .set_stock(
                first,
                ResourceId::new("grain").expect("valid resource ID"),
                250,
            )
            .expect("valid stock");
        let campaign = Campaign::new(Simulation::new(91), gameplay);

        let source = campaign.to_save_json().expect("serialize campaign");
        let loaded = Campaign::from_save_json(&source).expect("load campaign");

        assert_eq!(loaded.simulation(), campaign.simulation());
        assert_eq!(loaded.gameplay(), campaign.gameplay());
    }

    #[test]
    fn campaign_save_defaults_new_territory_fields_for_older_payloads() {
        let attacker = EntityId(1);
        let defender = EntityId(2);
        let mut gameplay = GameplayState::default();
        gameplay
            .diplomacy
            .declare_war(War {
                id: 12,
                casus_belli: "resource_dispute".to_owned(),
                attackers: BTreeSet::from([attacker]),
                defenders: BTreeSet::from([defender]),
                warscore_bp: 0,
            })
            .expect("valid war");
        gameplay
            .diplomacy
            .propose_peace(PeaceOffer {
                id: 13,
                war_id: 12,
                proposer: attacker,
                recipient: defender,
                terms: BTreeMap::from([("white_peace".to_owned(), 1)]),
                transfers: Vec::new(),
            })
            .expect("valid peace offer");
        let campaign = Campaign::new(Simulation::new(92), gameplay);
        let mut payload: serde_json::Value =
            serde_json::from_str(&campaign.to_save_json().expect("serialize campaign"))
                .expect("valid campaign JSON");
        let gameplay_payload = payload["gameplay"]
            .as_object_mut()
            .expect("gameplay object");
        gameplay_payload.remove("territories");
        gameplay_payload.remove("decision_history");
        let offers = payload["gameplay"]["diplomacy"]["peace_offers"]
            .as_object_mut()
            .expect("peace offers object");
        offers
            .values_mut()
            .next()
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("transfers");

        let loaded = Campaign::from_save_json(
            &serde_json::to_string(&payload).expect("serialize old campaign payload"),
        )
        .expect("load old campaign payload");
        assert_eq!(loaded.gameplay().territories, TerritoryOwnership::default());
        assert!(
            loaded.gameplay().diplomacy.peace_offers()[&13]
                .transfers
                .is_empty()
        );
    }

    #[test]
    fn campaign_saves_decision_history_and_queued_effects() {
        let player = PlayerId(1);
        let mut decisions = DecisionCatalog::default();
        decisions
            .insert(DecisionDefinition {
                id: "found_outpost".to_owned(),
                recipient: player,
                localization_key: "decision.found_outpost".to_owned(),
                trigger: TriggerExpr::Always,
                once: true,
                cooldown_ticks: None,
                effects: vec![moltke_core::CommandAction::CreateEntity {
                    entity_id: EntityId(50),
                }],
            })
            .expect("valid decision");
        let mut campaign = Campaign::new(Simulation::new(93), GameplayState::default());
        assert!(
            campaign
                .decision_is_available(&decisions, "found_outpost", player)
                .expect("decision availability")
        );
        let commands = campaign
            .execute_decision(&decisions, "found_outpost", player, 7)
            .expect("execute decision");
        assert_eq!(commands.len(), 1);
        assert!(
            !campaign
                .decision_is_available(&decisions, "found_outpost", player)
                .expect("once-only decision is used")
        );

        let json = campaign.to_save_json().expect("save campaign");
        let restored = Campaign::from_save_json(&json).expect("load campaign");
        assert_eq!(
            restored
                .gameplay()
                .decision_history
                .last_used("found_outpost", player),
            Some(Tick(0))
        );
        assert_eq!(restored.simulation().queued_commands(), commands);
    }

    #[test]
    fn campaign_save_rejects_unknown_envelope_versions() {
        let campaign = Campaign::new(Simulation::new(91), GameplayState::default());
        let mut save: serde_json::Value =
            serde_json::from_str(&campaign.to_save_json().expect("serialize campaign"))
                .expect("valid campaign JSON");
        save["format_version"] = serde_json::Value::from(CAMPAIGN_SAVE_VERSION + 1);

        assert!(matches!(
            Campaign::from_save_json(&serde_json::to_string(&save).expect("serialize fixture")),
            Err(CampaignSaveError::UnsupportedFormat(2))
        ));
    }
}
