-- Example mod script for the Moltke Lua command bridge.
-- The VM receives a read-only world snapshot and returns typed commands.
-- Implicit Lua randomness is disabled by the engine sandbox.

return {
    {
        kind = "create_entity",
        entity_id = 501,
    },
    {
        kind = "add_entity_tag",
        entity_id = 501,
        tag = "scripted_species",
    },
    {
        kind = "set_component_field",
        entity_id = 501,
        component = "identity",
        field = "name",
        value_kind = "text",
        value = "Luminari",
    },
}
