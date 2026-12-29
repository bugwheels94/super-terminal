local obj = {}
obj.__index = obj

obj.name = "ProjectDesktops"
obj.version = "1.0"
obj.author = "super-terminal"
obj.homepage = "https://github.com/bugwheels94/super-terminal"
obj.license = "MIT - https://opensource.org/licenses/MIT"

local DEFAULTS = {
  projects = 5,
  roles = { "Browser", "IDE", "Terminal" },
  homeRole = 3,
  colors = { "🔵", "🟢", "🟠", "🟣", "🟡", "🔴", "🟤", "⚪", "⚫" },
  sounds = { "Glass", "Ping", "Hero", "Submarine", "Purr", "Tink", "Funk", "Pop", "Blow" },
  projectMods = { "alt" },
  projectKeys = { "1", "2", "3", "q", "w", "e", "a", "s", "d" },
  roleMods = { "ctrl" },
  rename = { { "ctrl", "alt" }, "r" },
  desktopMods = { { "ctrl", "alt", "cmd" }, { "ctrl", "alt", "cmd", "shift" } },
  setShortcuts = true,
  desktopWarning = true,
  menubar = true,
  secureInputWarning = true,
  toastSeconds = 1.8,
  superTerminal = nil,
  superTerminalOptions = nil,
}

local DIGITS = { "1", "2", "3", "4", "5", "6", "7", "8", "9", "0" }
local FLAGS = { shift = 0x20000, ctrl = 0x40000, alt = 0x80000, cmd = 0x100000 }
local HOTKEYS_PLIST = os.getenv("HOME") .. "/Library/Preferences/com.apple.symbolichotkeys.plist"
local ACTIVATE_SETTINGS = "/System/Library/PrivateFrameworks/SystemAdministration.framework/Resources/activateSettings -u"
local NAMES_KEY, ROLES_KEY = "ProjectDesktops.names", "ProjectDesktops.lastRole"
local ORDER_KEY = "ProjectDesktops.order"
local KEYS_KEY = "ProjectDesktops.keys"
local LEGACY_NAMES_KEY, LEGACY_ROLES_KEY = "projectNames", "lastRole3"

function obj:_per()
  return #self.config.roles
end

function obj:_desktopOf(p, r)
  return (p - 1) * self:_per() + r
end

function obj:_slotOf(desktop)
  if not desktop or desktop < 1 or desktop > self.config.projects * self:_per() then return nil end
  return math.ceil(desktop / self:_per()), (desktop - 1) % self:_per() + 1
end

function obj:_key(desktop)
  local mods = self.config.desktopMods[math.ceil(desktop / 10)]
  if not mods then return nil end
  return mods, DIGITS[(desktop - 1) % 10 + 1]
end

function obj:_load(key, legacy, valid, fill)
  local stored = hs.settings.get(key)
  if stored == nil then stored = hs.settings.get(legacy) end
  local list = {}
  for p = 1, self.config.projects do
    local v = type(stored) == "table" and stored[p] or nil
    list[p] = valid(v) and v or fill
  end
  return list
end

function obj:_loadOrder()
  local stored, seen, order = hs.settings.get(ORDER_KEY), {}, {}
  if type(stored) == "table" and #stored == self.config.projects then
    for k = 1, #stored do
      local p = type(stored[k]) == "number" and math.tointeger(stored[k])
      if not p or p < 1 or p > self.config.projects or seen[p] then order = {} break end
      seen[p], order[k] = true, p
    end
  end
  if #order ~= self.config.projects then
    order = {}
    for p = 1, self.config.projects do order[p] = p end
  end
  return order
end

function obj:_posOf(p)
  for k, v in ipairs(self.order) do
    if v == p then return k end
  end
  return p
end

function obj:_keyCount()
  return math.min(self.config.projects, 9)
end

function obj:_parseKeys(text)
  local keys, seen = {}, {}
  for ch in (type(text) == "string" and text or ""):lower():gsub("[%s,]", ""):gmatch(".") do
    if not ch:match("[a-z0-9]") then return nil, "Use only letters and digits." end
    if seen[ch] then return nil, ch:upper() .. " is there twice." end
    seen[ch] = true
    table.insert(keys, ch)
  end
  if #keys ~= self:_keyCount() then
    return nil, "Type " .. self:_keyCount() .. " keys, one per project (you typed " .. #keys .. ")."
  end
  return keys
end

function obj:_loadKeys()
  local stored = self:_parseKeys(hs.settings.get(KEYS_KEY))
  if stored then return stored end
  local keys = {}
  for k = 1, self:_keyCount() do keys[k] = self.config.projectKeys[k] end
  return keys
end

function obj:_keyText(k)
  local key = self.keys[k]
  return key and (self:_modText(self.config.projectMods) .. tostring(key):upper()) or ("#" .. k)
end

function obj:_bindProjectKeys()
  for _, hk in pairs(self.projectHotkeys or {}) do hk:delete() end
  self.projectHotkeys = {}
  local failed = {}
  for k, key in pairs(self.keys) do
    local hk = hs.hotkey.bind(self.config.projectMods, tostring(key), function()
      if self.st then self.st:noteHotkey() end
      self:goProject(self.order[k])
    end)
    if hk then self.projectHotkeys[k] = hk else table.insert(failed, self:_keyText(k)) end
  end
  if #failed > 0 then
    hs.alert.show("Can't use " .. table.concat(failed, ", ") .. ": another shortcut may have it", 6)
  end
end

function obj:setProjectKeys(text)
  if text == nil or text:match("^[%s,]*$") then
    hs.settings.clear(KEYS_KEY)
  else
    local keys, err = self:_parseKeys(text)
    if not keys then return false, err end
    hs.settings.set(KEYS_KEY, table.concat(keys))
  end
  self.keys = self:_loadKeys()
  self:_bindProjectKeys()
  self:refresh()
  return true
end

function obj:editProjectKeys()
  local prev = hs.window.frontmostWindow()
  hs.focus()
  local text, err = table.concat(self.keys, " "):upper(), nil
  while true do
    local btn
    btn, text = hs.dialog.textPrompt("Project keys",
      (err and ("⚠ " .. err .. "\n\n") or "")
        .. "The keys that go to your projects with " .. self:_modText(self.config.projectMods)
        .. ", in the order of the menu.\nLeave empty for the default.",
      text, "Save", "Cancel")
    if btn ~= "Save" then break end
    local ok
    ok, err = self:setProjectKeys(text)
    if ok then break end
  end
  if prev then prev:focus() end
end

function obj:_save()
  hs.settings.set(NAMES_KEY, self.names)
  hs.settings.set(ROLES_KEY, self.lastRole)
  hs.settings.set(ORDER_KEY, self.order)
end

function obj:move(p, k)
  if k < 1 or k > self.config.projects or self:_posOf(p) == k then return end
  table.remove(self.order, self:_posOf(p))
  table.insert(self.order, k, p)
  self:_save()
  self:refresh()
  self:toast(self:_color(p) .. "  " .. self:nameOf(p) .. "  →  " .. self:_keyText(k))
end

function obj:_slotSlug(p)
  local map = self.st and self.st:desktopProjects() or {}
  local order = { self.config.homeRole }
  for r = 1, self:_per() do
    if r ~= self.config.homeRole then table.insert(order, r) end
  end
  for _, r in ipairs(order) do
    local slug = map[self:_desktopOf(p, r)]
    if slug then return slug end
  end
  return nil
end

function obj:_detectedName(p)
  local slug = self:_slotSlug(p)
  return slug and self.st:projectName(slug)
end

function obj:nameOf(p)
  if self.names[p] ~= "" then return self.names[p] end
  return self:_detectedName(p) or ("Project " .. self:_posOf(p))
end

function obj:_color(p)
  return self.config.colors[p] or "◽"
end

function obj:syncShortcuts()
  local current = (hs.plist.read(HOTKEYS_PLIST) or {}).AppleSymbolicHotKeys or {}
  local changed = {}
  for desktop = 1, self.config.projects * self:_per() do
    local mods, key = self:_key(desktop)
    if mods then
      local flags = 0
      for _, mod in ipairs(mods) do flags = flags + FLAGS[mod] end
      local want = { string.byte(key), hs.keycodes.map[key], flags }
      local have = current[tostring(117 + desktop)]
      local p = have and have.enabled and have.value and have.value.parameters
      if not (p and p[1] == want[1] and p[2] == want[2] and p[3] == want[3]) then
        local entry = string.format(
          "<dict><key>enabled</key><true/><key>value</key><dict><key>parameters</key><array>"
            .. "<integer>%d</integer><integer>%d</integer><integer>%d</integer></array>"
            .. "<key>type</key><string>standard</string></dict></dict>",
          want[1], want[2], want[3])
        local _, ok = hs.execute(string.format(
          "defaults write com.apple.symbolichotkeys AppleSymbolicHotKeys -dict-add %d '%s'", 117 + desktop, entry))
        if ok then table.insert(changed, desktop) end
      end
    end
  end
  if #changed > 0 then
    hs.execute(ACTIVATE_SETTINGS)
    hs.alert.show("Set desktop shortcuts: " .. table.concat(changed, ", "))
  end
  return changed
end

function obj:checkDesktops()
  local have = #(hs.spaces.spacesForScreen(hs.screen.mainScreen()) or {})
  local need = self.config.projects * self:_per()
  if have < need then
    hs.alert.show("Create " .. (need - have) .. " more desktops in Mission Control (" .. need .. " needed, " .. have .. " exist)", 8)
  end
  return need - have
end

function obj:refresh()
  if not self.bar then return end
  local badge = self.secureHolder and "🔒 " or ""
  if self.st then
    local live, total = self.st:count()
    if live > 0 then badge = "🔔" .. live .. "  " elseif total > 0 then badge = "🔌" .. total .. "  " end
  end
  local a = self.active
  self.bar:setTitle(badge .. self:_color(a) .. " " .. self:nameOf(a) .. " · " .. self.config.roles[self.lastRole[a]])
end

function obj:_modText(mods)
  local text = { cmd = "⌘", ctrl = "⌃", alt = "⌥", shift = "⇧" }
  local out = ""
  for _, mod in ipairs(mods) do out = out .. (text[mod] or mod) end
  return out
end

function obj:_menu()
  local items = self.st and self.st:menuItems() or {}
  if self.secureHolder then
    table.insert(items, 1, { title = "🔒 " .. self.secureHolder .. " is blocking shortcuts (Secure Input): quit it to fix" })
    table.insert(items, 2, { title = "-" })
  end
  local rm = self:_modText(self.config.roleMods)
  for k, p in ipairs(self.order) do
    table.insert(items, {
      title = self:_color(p) .. "  " .. self:nameOf(p) .. "    " .. self:_keyText(k),
      checked = (p == self.active),
      fn = function() self:go(p, self.lastRole[p]) end,
    })
  end
  table.insert(items, { title = "-" })
  for r = 1, self:_per() do
    table.insert(items, {
      title = self.config.roles[r] .. "    " .. rm .. r,
      checked = (r == self.lastRole[self.active]),
      fn = function() self:go(self.active, r) end,
    })
  end
  table.insert(items, { title = "-" })
  local renameText = self.config.rename and ("    " .. self:_modText(self.config.rename[1]) .. self.config.rename[2]:upper()) or ""
  table.insert(items, { title = "Rename " .. self:nameOf(self.active) .. "…" .. renameText, fn = function() self:rename(self.active) end })
  local sub, moves = {}, {}
  for k, p in ipairs(self.order) do
    local auto = self.names[p] == "" and "  (automatic)" or ""
    table.insert(sub, { title = self:_color(p) .. "  " .. self:nameOf(p) .. auto .. "…", fn = function() self:rename(p) end })
    local to = {}
    for j = 1, self.config.projects do
      table.insert(to, { title = "To " .. self:_keyText(j), disabled = (j == k), fn = function() self:move(p, j) end })
    end
    table.insert(moves, { title = self:_color(p) .. "  " .. self:nameOf(p) .. "    " .. self:_keyText(k), menu = to })
  end
  table.insert(items, { title = "Rename project", menu = sub })
  table.insert(items, { title = "Move project", menu = moves })
  table.insert(items, { title = "Project keys…", fn = function() self:editProjectKeys() end })
  table.insert(items, { title = "-" })
  table.insert(items, { title = "Reload config", fn = hs.reload })
  return items
end

function obj:go(p, r)
  self.active, self.lastRole[p] = p, r
  local mods, key = self:_key(self:_desktopOf(p, r))
  if mods then hs.eventtap.keyStroke(mods, key, 0) end
  self:_save()
  self:refresh()
end

function obj:goProject(p)
  self:go(p, self.lastRole[p])
  self:toast(self:_color(p) .. "  " .. self:nameOf(p))
end

function obj:toast(text)
  if self.toastCanvas then self.toastCanvas:delete(); self.toastCanvas = nil end
  local screen = hs.screen.mainScreen():frame()
  local styled = hs.styledtext.new(text, { font = { size = 28 }, color = { white = 1 } })
  local size = hs.drawing.getTextDrawingSize(styled)
  local w, h = size.w + 40, size.h + 24
  local c = hs.canvas.new({ x = screen.x + screen.w - w - 24, y = screen.y + screen.h - h - 24, w = w, h = h })
  c:level(hs.canvas.windowLevels.overlay)
  c:behaviorAsLabels({ "canJoinAllSpaces", "stationary" })
  c[1] = { type = "rectangle", action = "fill", fillColor = { white = 0.08, alpha = 0.85 },
           roundedRectRadii = { xRadius = 14, yRadius = 14 } }
  c[2] = { type = "text", text = styled, frame = { x = 20, y = 12, w = size.w + 2, h = size.h } }
  c:show(0.05)
  self.toastCanvas = c
  hs.timer.doAfter(self.config.toastSeconds, function()
    if self.toastCanvas == c then self.toastCanvas = nil; c:delete(0.4) end
  end)
end

function obj:rename(p)
  p = p or self.active
  local prev = hs.window.frontmostWindow()
  hs.focus()
  local detected = self:_detectedName(p)
  local btn, text = hs.dialog.textPrompt(
    "Rename project " .. self:_posOf(p),
    self:_keyText(self:_posOf(p)) .. "  ·  desktops " .. self:_desktopOf(p, 1) .. "–" .. self:_desktopOf(p, self:_per())
      .. "\nLeave empty to use the Super Terminal project on these desktops"
      .. (detected and (" (now: " .. detected .. ")") or "") .. ".",
    self.names[p], "Save", "Cancel")
  if prev then prev:focus() end
  if btn ~= "Save" then return end
  self.names[p] = (text or ""):gsub("^%s+", ""):gsub("%s+$", "")
  self:_save()
  self:refresh()
end

function obj:_syncFromSpace()
  local cur = hs.spaces.focusedSpace()
  for idx, id in ipairs(hs.spaces.spacesForScreen() or {}) do
    if id == cur then
      local p, r = self:_slotOf(idx)
      if p then
        self.active, self.lastRole[p] = p, r
        self:_save()
        self:refresh()
      end
      return
    end
  end
end

function obj:_secureInputPID()
  local out = hs.execute([[ioreg -l -w 0 -d 1 | grep -o 'kCGSSessionSecureInputPID"=[0-9]*' | head -n 1]])
  return tonumber((out or ""):match("=(%d+)"))
end

function obj:_checkSecureInput()
  local holder
  if hs.eventtap.isSecureInputEnabled() then
    local pid = self:_secureInputPID()
    local front = hs.application.frontmostApplication()
    if pid and not (front and front:pid() == pid) then
      local app = hs.application.applicationForPID(pid)
      holder = app and app:name() or ("process " .. pid)
    end
  end
  if holder ~= self.secureHolder then
    self.secureHolder = holder
    self:refresh()
  end
end

function obj:_superTerminalOptions()
  local opts = {
    label = function(desktop)
      local p, r = self:_slotOf(desktop)
      if not p then return nil end
      local mine = self.names[p] ~= "" and (" " .. self.names[p]) or ""
      return self:_color(p) .. mine .. " " .. self:_keyText(self:_posOf(p)) .. " · " .. self.config.roles[r]
    end,
    go = function(desktop)
      local p, r = self:_slotOf(desktop)
      if p then self:go(p, r) end
    end,
    sound = function(desktop)
      local p = self:_slotOf(desktop)
      return p and self.config.sounds[p] or "Pop"
    end,
    slots = function()
      local list = {}
      for k, p in ipairs(self.order) do
        list[k] = {
          name = self:nameOf(p),
          key = self.keys[k] or false,
          label = self:_color(p) .. " " .. self:_keyText(k) .. " · " .. self.config.roles[self.lastRole[p]],
          slug = self:_slotSlug(p),
          go = function() self:goProject(p) end,
        }
      end
      return list
    end,
    onChange = function() self:refresh() end,
  }
  for k, v in pairs(self.config.superTerminalOptions or {}) do opts[k] = v end
  return opts
end

function obj:start(config)
  self.config = {}
  for k, v in pairs(DEFAULTS) do self.config[k] = v end
  for k, v in pairs(config or {}) do self.config[k] = v end
  local per = self:_per()
  local home = self.config.homeRole
  if type(home) ~= "number" or home < 1 or home > per then self.config.homeRole = per end

  self.names = self:_load(NAMES_KEY, LEGACY_NAMES_KEY, function(v) return type(v) == "string" end, "")
  self.lastRole = self:_load(ROLES_KEY, LEGACY_ROLES_KEY,
    function(v) return type(v) == "number" and v >= 1 and v <= per end, self.config.homeRole)
  self.order = self:_loadOrder()
  self.keys = self:_loadKeys()
  self.active = self.order[1]
  self.hotkeys = {}

  if self.config.setShortcuts then self:syncShortcuts() end
  if self.config.desktopWarning then self:checkDesktops() end

  if self.config.menubar then
    self.bar = hs.menubar.new()
    if self.bar then self.bar:setMenu(function() return self:_menu() end) end
  end

  self:_bindProjectKeys()
  for r = 1, per do
    if r <= 9 then
      table.insert(self.hotkeys, hs.hotkey.bind(self.config.roleMods, tostring(r), function()
        self:go(self.active, r)
      end))
    end
  end
  if self.config.rename then
    table.insert(self.hotkeys, hs.hotkey.bind(self.config.rename[1], self.config.rename[2], function()
      self:rename(self.active)
    end))
  end

  self.spaceWatcher = hs.spaces.watcher.new(function() self:_syncFromSpace() end):start()
  if self.config.secureInputWarning then
    self.secureTimer = hs.timer.doEvery(3, function() self:_checkSecureInput() end)
  end

  if self.config.superTerminal then
    self.st = self.config.superTerminal:start(self:_superTerminalOptions())
  end

  self:_syncFromSpace()
  self:refresh()
  return self
end

function obj:stop()
  for _, hk in ipairs(self.hotkeys or {}) do hk:delete() end
  self.hotkeys = {}
  for _, hk in pairs(self.projectHotkeys or {}) do hk:delete() end
  self.projectHotkeys = {}
  for _, key in ipairs({ "spaceWatcher", "secureTimer" }) do
    if self[key] then pcall(function() self[key]:stop() end) end
    self[key] = nil
  end
  if self.bar then self.bar:delete(); self.bar = nil end
  if self.toastCanvas then self.toastCanvas:delete(); self.toastCanvas = nil end
  if self.st then self.st:stop(); self.st = nil end
  return self
end

return obj
