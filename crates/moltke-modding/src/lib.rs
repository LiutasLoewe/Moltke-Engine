//! A constrained Lua 5.4 runtime for future Moltke content and gameplay rules.
//!
//! Scripts read immutable ordered snapshots and return validated commands.

use mlua::{Lua, LuaOptions, StdLib, Table, Value, chunk::ChunkMode, ffi};
use moltke_core::{
    CommandAction, ComponentValue, CountryId, CountryTag, EntityId, EntityStore, Fixed, Modifier,
    ModifierId, ModifierKind, PlayerId, ProvinceId, QueuedCommand, Simulation, StatId, Tick,
};
use std::cell::Cell;
use std::ffi::{CStr, c_int, c_void};
use std::rc::Rc;

const INSTRUCTION_CHECK_INTERVAL: u32 = 1_000;
const BUDGET_EXCEEDED: &CStr = c"script instruction budget exceeded";

/// Replaces functions whose results differ between runs or machines.
const PRELUDE: &str = include_str!("prelude.lua");

/// Instruction budget of one VM, shared with the hook through the registry.
#[derive(Default)]
struct Budget {
    remaining_checks: Cell<u64>,
    /// Read by the sandbox `pcall`, so a script cannot catch the abort and
    /// carry on.
    exhausted: Cell<bool>,
}

/// Its address is the registry key of the VM's [`Budget`].
static BUDGET_KEY: u8 = 0;

fn budget_key() -> *const c_void {
    (&raw const BUDGET_KEY).cast()
}

struct RestrictedVm {
    // Declared before `budget`: the VM holds a pointer to it and closes first.
    lua: Lua,
    budget: Rc<Budget>,
}

pub struct LuaSandbox {
    vm: RestrictedVm,
    memory_limit_bytes: usize,
}

impl LuaSandbox {
    /// Creates a Lua VM with a memory cap and only the table, string, math, and
    /// UTF-8 libraries. File, process, clock, and module access do not exist in
    /// the VM.
    pub fn new(memory_limit_bytes: usize) -> mlua::Result<Self> {
        if memory_limit_bytes == 0 {
            return Err(mlua::Error::RuntimeError(
                "script memory limit must be greater than zero".to_owned(),
            ));
        }
        Ok(Self {
            vm: RestrictedVm::new(memory_limit_bytes)?,
            memory_limit_bytes,
        })
    }

    /// Executes one chunk with a conservative VM-instruction budget.
    ///
    /// Checks happen in blocks of up to 1,000 Lua VM instructions. Scripts can
    /// access only standard-library values and functions installed by the host.
    pub fn execute(
        &self,
        chunk_name: &str,
        source: &str,
        instruction_budget: u64,
    ) -> mlua::Result<()> {
        if instruction_budget == 0 {
            return Err(mlua::Error::RuntimeError(
                "script instruction budget must be greater than zero".to_owned(),
            ));
        }

        self.vm.start_budget(instruction_budget)?;

        self.vm
            .lua
            .load(source)
            .set_name(chunk_name)
            .set_mode(ChunkMode::Text)
            .exec()
    }

    /// Evaluates one isolated Lua chunk against a read-only snapshot and
    /// converts its returned command array into validated, ordered engine
    /// commands. A fresh VM prevents globals from leaking between script runs.
    pub fn execute_commands(
        &self,
        chunk_name: &str,
        source: &str,
        simulation: &Simulation,
        player_id: PlayerId,
        first_sequence: u64,
        instruction_budget: u64,
    ) -> mlua::Result<Vec<QueuedCommand>> {
        if instruction_budget == 0 {
            return Err(mlua::Error::RuntimeError(
                "script instruction budget must be greater than zero".to_owned(),
            ));
        }
        let vm = RestrictedVm::new(self.memory_limit_bytes)?;
        let lua = &vm.lua;
        install_snapshot(lua, simulation)?;
        vm.start_budget(instruction_budget)?;

        // The budget stays active while commands are read, because a returned
        // table can still run script code through its metamethods.
        let result = lua
            .load(source)
            .set_name(chunk_name)
            .set_mode(ChunkMode::Text)
            .eval::<Value>()?;
        let Value::Table(commands) = result else {
            return Err(mlua::Error::RuntimeError(
                "simulation script must return an array of command tables".to_owned(),
            ));
        };
        let count = commands.raw_len();
        if count > 4_096 {
            return Err(mlua::Error::RuntimeError(
                "simulation script returned more than 4096 commands".to_owned(),
            ));
        }
        let next_tick =
            Tick(
                simulation.state().tick().0.checked_add(1).ok_or_else(|| {
                    mlua::Error::RuntimeError("simulation tick overflow".to_owned())
                })?,
            );
        let mut output = Vec::with_capacity(count);
        for index in 1..=count {
            let value = commands.raw_get::<Value>(index)?;
            let action = parse_command(value)?;
            let sequence = first_sequence
                .checked_add(u64::try_from(index - 1).map_err(|_| {
                    mlua::Error::RuntimeError("script command sequence overflow".to_owned())
                })?)
                .ok_or_else(|| {
                    mlua::Error::RuntimeError("script command sequence overflow".to_owned())
                })?;
            output.push(QueuedCommand::new(next_tick, player_id, sequence, action));
        }
        Ok(output)
    }
}

impl RestrictedVm {
    fn new(memory_limit_bytes: usize) -> mlua::Result<Self> {
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
            LuaOptions::default(),
        )?;
        lua.set_memory_limit(memory_limit_bytes)?;

        let budget = Rc::new(Budget::default());
        let budget_pointer = Rc::as_ptr(&budget).cast_mut().cast::<c_void>();
        // SAFETY: both calls use the stack slots reserved by `exec_raw` and
        // leave it balanced. `RestrictedVm` keeps the budget alive for longer
        // than the VM that stores this pointer.
        unsafe {
            lua.exec_raw::<()>((), |state| {
                ffi::lua_pushlightuserdata(state, budget_pointer);
                ffi::lua_rawsetp(state, ffi::LUA_REGISTRYINDEX, budget_key());
            })?;
        }

        let flag = Rc::clone(&budget);
        let is_exhausted = lua.create_function(move |_, ()| Ok(flag.exhausted.get()))?;
        lua.load(PRELUDE)
            .set_name("=moltke-prelude")
            .call::<()>(is_exhausted)?;
        Ok(Self { lua, budget })
    }

    fn start_budget(&self, instruction_budget: u64) -> mlua::Result<()> {
        let interval = instruction_budget.clamp(1, u64::from(INSTRUCTION_CHECK_INTERVAL));
        self.budget
            .remaining_checks
            .set(instruction_budget / interval);
        self.budget.exhausted.set(false);
        // SAFETY: `lua_sethook` does not touch the Lua stack and cannot fail.
        unsafe {
            self.lua.exec_raw::<()>((), |state| {
                ffi::lua_sethook(
                    state,
                    Some(budget_hook),
                    ffi::LUA_MASKCOUNT,
                    interval as c_int,
                );
            })
        }
    }
}

/// Counts instructions and aborts the script when none are left.
///
/// This replaces `Lua::set_hook`, whose error path closes the script's
/// `<close>` variables while Lua still has hooks turned off. An endless
/// `__close` handler could then never be interrupted. Raising the error
/// directly lets Lua turn hooks back on first.
///
/// `luaL_error` unwinds past this frame, so it must not own anything with a
/// destructor.
unsafe extern "C-unwind" fn budget_hook(state: *mut ffi::lua_State, _: *mut ffi::lua_Debug) {
    // SAFETY: Lua guarantees free stack slots inside a hook. The registry entry
    // is written once by `RestrictedVm::new`, scripts cannot reach it, and the
    // budget it points to outlives the VM.
    unsafe {
        ffi::lua_rawgetp(state, ffi::LUA_REGISTRYINDEX, budget_key());
        let budget = ffi::lua_touserdata(state, -1).cast::<Budget>().as_ref();
        ffi::lua_pop(state, 1);
        if let Some(budget) = budget {
            let remaining = budget.remaining_checks.get();
            if remaining > 1 {
                budget.remaining_checks.set(remaining - 1);
                return;
            }
            budget.exhausted.set(true);
        }
        // From here on every instruction fails. Otherwise a `__close` handler
        // could register itself again within the next interval, forever.
        ffi::lua_sethook(state, Some(budget_hook), ffi::LUA_MASKCOUNT, 1);
        ffi::luaL_error(state, BUDGET_EXCEEDED.as_ptr());
    }
}

fn install_snapshot(lua: &Lua, simulation: &Simulation) -> mlua::Result<()> {
    let snapshot = lua.create_table()?;
    snapshot.set("tick", simulation.state().tick().0)?;
    let countries = lua.create_table()?;
    for (index, (id, country)) in simulation.state().countries().iter().enumerate() {
        let row = lua.create_table()?;
        row.set("id", id.0)?;
        row.set("tag", country.tag.as_str())?;
        row.set("stability_bp", country.stability_bp)?;
        let lua_index = i64::try_from(index + 1)
            .map_err(|_| mlua::Error::RuntimeError("country snapshot is too large".to_owned()))?;
        countries.raw_set(lua_index, row)?;
    }
    snapshot.set("countries", countries)?;

    let provinces = lua.create_table()?;
    for (index, (id, province)) in simulation.state().provinces().iter().enumerate() {
        let row = lua.create_table()?;
        row.set("id", id.0)?;
        if let Some(owner) = province.owner {
            row.set("owner_id", owner.0)?;
        }
        let lua_index = i64::try_from(index + 1)
            .map_err(|_| mlua::Error::RuntimeError("province snapshot is too large".to_owned()))?;
        provinces.raw_set(lua_index, row)?;
    }
    snapshot.set("provinces", provinces)?;

    let entities = lua.create_table()?;
    for (index, (id, entity)) in simulation.state().entities().entities().iter().enumerate() {
        let row = lua.create_table()?;
        row.set("id", id.0)?;
        let tags = lua.create_table()?;
        for (tag_index, tag) in entity.tags.iter().enumerate() {
            tags.raw_set(
                i64::try_from(tag_index + 1).map_err(|_| {
                    mlua::Error::RuntimeError("entity tag list is too large".to_owned())
                })?,
                tag.as_str(),
            )?;
        }
        row.set("tags", tags)?;
        let components = lua.create_table()?;
        for (component_name, fields) in &entity.components {
            let component = lua.create_table()?;
            for (field_name, value) in fields {
                component.set(field_name.as_str(), component_value_to_lua(lua, value)?)?;
            }
            components.set(component_name.as_str(), component)?;
        }
        row.set("components", components)?;
        entities.raw_set(
            i64::try_from(index + 1).map_err(|_| {
                mlua::Error::RuntimeError("entity snapshot is too large".to_owned())
            })?,
            row,
        )?;
    }
    snapshot.set("entities", entities)?;
    lua.globals().set("snapshot", snapshot)
}

fn component_value_to_lua(lua: &Lua, value: &ComponentValue) -> mlua::Result<Table> {
    let result = lua.create_table()?;
    match value {
        ComponentValue::Integer(value) => {
            result.set("kind", "integer")?;
            result.set("value", *value)?;
        }
        ComponentValue::Fixed(value) => {
            result.set("kind", "fixed")?;
            result.set("value_raw", value.raw())?;
        }
        ComponentValue::Boolean(value) => {
            result.set("kind", "boolean")?;
            result.set("value", *value)?;
        }
        ComponentValue::Text(value) => {
            result.set("kind", "text")?;
            result.set("value", value.as_str())?;
        }
        ComponentValue::Reference(value) => {
            result.set("kind", "reference")?;
            result.set("entity_id", value.0)?;
        }
    }
    Ok(result)
}

fn parse_command(value: Value) -> mlua::Result<CommandAction> {
    let Value::Table(command) = value else {
        return Err(mlua::Error::RuntimeError(
            "each returned command must be a table".to_owned(),
        ));
    };
    let kind: String = command.get("kind")?;
    match kind.as_str() {
        "create_entity" => Ok(CommandAction::CreateEntity {
            entity_id: EntityId(command.get("entity_id")?),
        }),
        "add_entity_tag" => {
            let tag: String = command.get("tag")?;
            EntityStore::validate_key(&tag)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            Ok(CommandAction::AddEntityTag {
                entity_id: EntityId(command.get("entity_id")?),
                tag,
            })
        }
        "remove_entity_tag" => {
            let tag: String = command.get("tag")?;
            EntityStore::validate_key(&tag)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            Ok(CommandAction::RemoveEntityTag {
                entity_id: EntityId(command.get("entity_id")?),
                tag,
            })
        }
        "set_component_field" => {
            let component: String = command.get("component")?;
            let field: String = command.get("field")?;
            EntityStore::validate_key(&component)
                .and_then(|_| EntityStore::validate_key(&field))
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            let kind: String = command.get("value_kind")?;
            let value = match kind.as_str() {
                "integer" => ComponentValue::Integer(command.get("value")?),
                "fixed" => ComponentValue::Fixed(Fixed::from_raw(command.get("value_raw")?)),
                "boolean" => ComponentValue::Boolean(command.get("value")?),
                "text" => ComponentValue::Text(command.get("value")?),
                "reference" => {
                    let id = optional_u64(&command, "value_entity_id")?.ok_or_else(|| {
                        mlua::Error::RuntimeError(
                            "value_entity_id must be a nonnegative integer".to_owned(),
                        )
                    })?;
                    ComponentValue::Reference(EntityId(id))
                }
                _ => {
                    return Err(mlua::Error::RuntimeError(
                        "value_kind must be integer, fixed, boolean, text, or reference".to_owned(),
                    ));
                }
            };
            Ok(CommandAction::SetComponentField {
                entity_id: EntityId(command.get("entity_id")?),
                component,
                field,
                value,
            })
        }
        "remove_component_field" => {
            let component: String = command.get("component")?;
            let field: String = command.get("field")?;
            EntityStore::validate_key(&component)
                .and_then(|_| EntityStore::validate_key(&field))
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            Ok(CommandAction::RemoveComponentField {
                entity_id: EntityId(command.get("entity_id")?),
                component,
                field,
            })
        }
        "add_country" => {
            let country_id = CountryId(command.get("country_id")?);
            let tag: String = command.get("tag")?;
            let tag = CountryTag::new(tag)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            Ok(CommandAction::AddCountry { country_id, tag })
        }
        "add_province" => {
            let province_id = ProvinceId(command.get("province_id")?);
            let owner = optional_u32(&command, "owner_id")?.map(CountryId);
            Ok(CommandAction::AddProvince { province_id, owner })
        }
        "transfer_province" => {
            let province_id = ProvinceId(command.get("province_id")?);
            let new_owner = optional_u32(&command, "new_owner_id")?.map(CountryId);
            Ok(CommandAction::TransferProvince {
                province_id,
                new_owner,
            })
        }
        "set_country_stability" => Ok(CommandAction::SetCountryStability {
            country_id: CountryId(command.get("country_id")?),
            stability_bp: command.get("stability_bp")?,
        }),
        "set_stat" => {
            let entity = EntityId(command.get("entity_id")?);
            let stat: String = command.get("stat")?;
            let stat = StatId::new(stat)
                .map_err(|error| mlua::Error::RuntimeError(format!("invalid stat: {error:?}")))?;
            let value = Fixed::from_raw(command.get("value_raw")?);
            Ok(CommandAction::SetStat {
                entity,
                stat,
                value,
            })
        }
        "add_modifier" => {
            let modifier_id = ModifierId(command.get("modifier_id")?);
            let target = EntityId(command.get("target_entity_id")?);
            let stat: String = command.get("stat")?;
            let stat = StatId::new(stat)
                .map_err(|error| mlua::Error::RuntimeError(format!("invalid stat: {error:?}")))?;
            let kind: String = command.get("modifier_kind")?;
            let kind = match kind.as_str() {
                "additive" => ModifierKind::Additive,
                "multiplicative" => ModifierKind::Multiplicative,
                _ => {
                    return Err(mlua::Error::RuntimeError(
                        "modifier_kind must be additive or multiplicative".to_owned(),
                    ));
                }
            };
            let source: String = command.get("source")?;
            let expires_at = optional_u64(&command, "expires_at_tick")?.map(Tick);
            Ok(CommandAction::AddModifier {
                modifier: Modifier {
                    id: modifier_id,
                    target,
                    stat,
                    kind,
                    value: Fixed::from_raw(command.get("value_raw")?),
                    source,
                    expires_at,
                },
            })
        }
        _ => Err(mlua::Error::RuntimeError(format!(
            "unsupported command kind: {kind}"
        ))),
    }
}

fn optional_u32(table: &Table, key: &str) -> mlua::Result<Option<u32>> {
    match table.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Integer(value) if (0..=i64::from(u32::MAX)).contains(&value) => {
            Ok(Some(value as u32))
        }
        _ => Err(mlua::Error::RuntimeError(format!(
            "{key} must be a nonnegative 32-bit integer or nil"
        ))),
    }
}

fn optional_u64(table: &Table, key: &str) -> mlua::Result<Option<u64>> {
    match table.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Integer(value) if value >= 0 => Ok(Some(value as u64)),
        _ => Err(mlua::Error::RuntimeError(format!(
            "{key} must be a nonnegative integer or nil"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    const MEMORY: usize = 8 * 1024 * 1024;

    fn run(source: &str) -> mlua::Result<Vec<QueuedCommand>> {
        LuaSandbox::new(MEMORY)?.execute_commands(
            "test",
            source,
            &Simulation::new(1),
            PlayerId(1),
            0,
            200_000,
        )
    }

    /// Runs the script on its own thread so an endless one fails the test
    /// instead of blocking the whole suite.
    fn run_with_timeout(source: &'static str) -> Result<usize, String> {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = run(source).map(|commands| commands.len());
            let _ = sender.send(result.map_err(|error| error.to_string()));
        });
        receiver
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("script escaped its instruction budget: {source}"))
    }

    #[test]
    fn scripts_cannot_reach_the_host_system() {
        for name in [
            "os",
            "io",
            "package",
            "require",
            "debug",
            "coroutine",
            "load",
            "loadfile",
            "dofile",
            "collectgarbage",
            "string.dump",
            "math.random",
            "math.randomseed",
        ] {
            let source = format!("assert({name} == nil, 'reachable') return {{}}");
            run(&source).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
    }

    #[test]
    fn precompiled_bytecode_is_rejected() {
        let sandbox = LuaSandbox::new(MEMORY).expect("sandbox");
        assert!(sandbox.execute("bytecode", "\x1bLua", 1_000).is_err());
    }

    #[test]
    fn endless_scripts_always_hit_the_instruction_budget() {
        for source in [
            "while true do end",
            "while true do pcall(function() while true do end end) end",
            "local function f() pcall(f) while true do pcall(f) end end f()",
            "while true do xpcall(function() while true do end end, function() while true do end end) end",
            "while true do pcall(function() local x <close> = setmetatable({}, { __close = function() while true do end end }) while true do end end) end",
            "for _ in next, {}, nil, setmetatable({}, { __close = function() while true do end end }) do end",
            "local function f() local x <close> = setmetatable({}, { __close = f }) while true do pcall(f) end end f()",
            "table.sort({ 1, 2, 3 }, function() while true do end end)",
            "string.gsub('a', 'a', function() while true do end end)",
            "string.format('%s', setmetatable({}, { __tostring = function() while true do end end }))",
            "error(setmetatable({}, { __tostring = function() while true do end end }))",
            "return { setmetatable({}, { __index = function() while true do end end }) }",
        ] {
            let error = run_with_timeout(source).expect_err("endless script must fail");
            assert!(
                error.contains("budget exceeded") || error.contains("overflow"),
                "{source}: {error}"
            );
        }
        assert!(
            run_with_timeout("setmetatable({}, { __gc = function() while true do end end })")
                .expect_err("finalizers are unavailable")
                .contains("__gc")
        );
    }

    #[test]
    fn persistent_vm_recovers_after_an_exhausted_budget() {
        let sandbox = LuaSandbox::new(MEMORY).expect("sandbox");
        assert!(sandbox.execute("loop", "while true do end", 5_000).is_err());
        sandbox
            .execute("next", "local x = 0 for i = 1, 10 do x = x + i end", 5_000)
            .expect("a new run receives a fresh budget");
    }

    #[test]
    fn table_iteration_order_is_the_same_in_every_vm() {
        let source = "
            local t = { zeta = 1, alpha = 1, mid = 1, [3] = 1, [1] = 1, [true] = 1, [false] = 1 }
            local by_pairs, by_next = '', ''
            for key in pairs(t) do by_pairs = by_pairs .. tostring(key) .. '.' end
            local key = next(t)
            while key ~= nil do by_next = by_next .. tostring(key) .. '.' key = next(t, key) end
            assert(by_pairs == by_next)
            return { { kind = 'add_entity_tag', entity_id = 1, tag = 'k' .. by_pairs } }";
        for _ in 0..20 {
            let commands = run(source).expect("deterministic iteration");
            assert_eq!(
                commands[0].action,
                CommandAction::AddEntityTag {
                    entity_id: EntityId(1),
                    tag: "k1.3.alpha.mid.zeta.false.true.".to_owned(),
                }
            );
        }
        assert!(run("for _ in pairs({ [{}] = 1 }) do end return {}").is_err());
    }

    #[test]
    fn replaced_library_functions_keep_their_usual_behavior() {
        run("
            local t = { a = 1, b = 2, c = 3 }
            for key in pairs(t) do t[key] = nil end
            assert(next(t) == nil)

            local list = {}
            for i = 1, 500 do list[i] = { rank = i % 7, order = i } end
            table.sort(list, function(l, r) return l.rank < r.rank end)
            for i = 2, #list do
              local l, r = list[i - 1], list[i]
              assert(l.rank < r.rank or (l.rank == r.rank and l.order < r.order))
            end
            local numbers = { 5, 3, 9, 1 }
            table.sort(numbers)
            assert(table.concat(numbers, ',') == '1,3,5,9')

            local custom = setmetatable({}, { __pairs = function() return function(_, k) if not k then return 1, 2 end end end })
            for k, v in pairs(custom) do assert(k == 1 and v == 2) end

            assert(tostring({}) == 'table' and tostring(12) == '12')
            assert(string.format('%s|%d|%5.1f|%%p', {}, 4, 2.5) == 'table|4|  2.5|%p')
            assert(('%s'):format(print) == 'function')
            assert(not pcall(string.format, '%p', {}))
            assert(not pcall(pairs, nil))

            assert(select('#', pcall(function() return 1, nil end)) == 3)
            local ok, message = pcall(error, 'plain')
            assert(not ok and message == 'plain')
            ok, message = xpcall(function(value) error(value, 0) end, function(m) return 'saw ' .. m end, 'x')
            assert(not ok and message == 'saw x')
            assert(select(2, xpcall(function(value) return value end, print, 7)) == 7)
            return {}")
        .expect("library behavior");
    }

    #[test]
    fn example_scripts_produce_commands() {
        assert_eq!(
            run(include_str!(
                "../../../examples/scripts/generic_entities.lua"
            ))
            .expect("entity example")
            .len(),
            4
        );
        run(include_str!("../../../examples/scripts/market_policy.lua")).expect("policy example");
    }
}
