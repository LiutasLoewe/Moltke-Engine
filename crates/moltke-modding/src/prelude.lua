-- Runs once in every new sandbox VM, before any mod code.
--
-- Stock Lua seeds its string hashes from the clock and from memory addresses,
-- so `pairs` and `next` visit the same table in a different order on every
-- run. Lockstep and replays need one order everywhere, so the functions that
-- would expose that order (or raw addresses) are replaced here.

local budget_exhausted = ...

local raw_next, raw_setmetatable, raw_tostring = next, setmetatable, tostring
local raw_format, raw_find, raw_gsub = string.format, string.find, string.gsub
local getmetatable, rawget, type, error, select = getmetatable, rawget, type, error, select
local pack, unpack, move = table.pack, table.unpack, table.move

local raw_pcall = pcall

local key_rank = { number = 1, string = 2, boolean = 3 }

local function rank_of(key)
  local rank = key_rank[type(key)]
  if not rank then
    error("tables with " .. type(key) .. " keys have no deterministic order; use an array", 0)
  end
  return rank
end

local function key_less(left, right)
  local left_rank, right_rank = rank_of(left), rank_of(right)
  if left_rank ~= right_rank then
    return left_rank < right_rank
  end
  if left_rank == 3 then
    return not left and right
  end
  return left < right
end

local function default_less(left, right)
  return left < right
end

-- Stable merge sort. The stock table.sort may pick pivots from the clock,
-- which can reorder elements that compare as equal.
local function stable_sort(list, less)
  less = less or default_less
  local count = #list
  local source, target = move(list, 1, count, 1, {}), {}
  local width = 1
  while width < count do
    for low = 1, count, width * 2 do
      local middle, high = low + width, low + width * 2
      if middle > count + 1 then middle = count + 1 end
      if high > count + 1 then high = count + 1 end
      local left, right = low, middle
      for index = low, high - 1 do
        if left < middle and (right >= high or not less(source[right], source[left])) then
          target[index] = source[left]
          left = left + 1
        else
          target[index] = source[right]
          right = right + 1
        end
      end
    end
    source, target = target, source
    width = width * 2
  end
  move(source, 1, count, 1, list)
end

local function check_table(value, name)
  if type(value) ~= "table" then
    error("bad argument #1 to '" .. name .. "' (table expected, got " .. type(value) .. ")", 3)
  end
end

local function metafield(value, field)
  local metatable = getmetatable(value)
  if type(metatable) == "table" then
    return rawget(metatable, field)
  end
end

table.sort = function(list, less)
  check_table(list, "sort")
  stable_sort(list, less)
end

pairs = function(value)
  local custom = metafield(value, "__pairs")
  if custom then
    local iterator, state, initial = custom(value)
    return iterator, state, initial
  end
  check_table(value, "pairs")
  local keys, count = {}, 0
  for key in raw_next, value do
    rank_of(key)
    count = count + 1
    keys[count] = key
  end
  stable_sort(keys, key_less)
  local index = 0
  return function()
    while index < count do
      index = index + 1
      local item = rawget(value, keys[index])
      if item ~= nil then
        return keys[index], item
      end
    end
  end, value, nil
end

next = function(value, previous)
  check_table(value, "next")
  local best
  for key in raw_next, value do
    if (previous == nil or key_less(previous, key)) and (best == nil or key_less(key, best)) then
      best = key
    end
  end
  if best == nil then
    return nil
  end
  return best, rawget(value, best)
end

-- Running out of instructions ends the script. Without this check a loop such
-- as `while true do pcall(work) end` would catch the abort and never stop.
local function rethrow_when_exhausted(succeeded, ...)
  if not succeeded and budget_exhausted() then
    error("script instruction budget exceeded", 0)
  end
  return succeeded, ...
end

pcall = function(...)
  return rethrow_when_exhausted(raw_pcall(...))
end

-- The stock xpcall runs its handler inside the failing call. For a budget abort
-- that is inside the instruction hook, where hooks are off and an endless
-- handler could not be stopped. Here the handler runs after the call returned.
local function handle(handler, succeeded, ...)
  if succeeded then
    return true, ...
  end
  return false, select(2, pcall(handler, ...))
end

xpcall = function(work, handler, ...)
  return handle(handler, pcall(work, ...))
end

-- Finalizers run with instruction hooks disabled, so an endless one could
-- never be stopped.
setmetatable = function(value, metatable)
  if type(metatable) == "table" and rawget(metatable, "__gc") ~= nil then
    error("__gc metamethods are not available to scripts", 2)
  end
  return raw_setmetatable(value, metatable)
end

local address_types = { table = true, ["function"] = true, userdata = true, thread = true }

tostring = function(value)
  if address_types[type(value)] and not metafield(value, "__tostring") then
    return type(value)
  end
  return raw_tostring(value)
end

string.format = function(format, ...)
  if type(format) == "string" and raw_find(raw_gsub(format, "%%%%", ""), "%%[^%a%%]*p") then
    error("string.format('%p') is not available to scripts", 2)
  end
  local arguments = pack(...)
  for index = 1, arguments.n do
    if address_types[type(arguments[index])] then
      arguments[index] = tostring(arguments[index])
    end
  end
  return raw_format(format, unpack(arguments, 1, arguments.n))
end

for _, name in ipairs({ "load", "loadfile", "dofile", "collectgarbage" }) do
  _G[name] = nil
end
string.dump = nil
math.random = nil
math.randomseed = nil
