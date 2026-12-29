local obj = {}
obj.__index = obj

obj.name = "SuperTerminal"
obj.version = "1.0"
obj.author = "super-terminal"
obj.homepage = "https://github.com/bugwheels94/super-terminal"
obj.license = "MIT - https://opensource.org/licenses/MIT"

local DEFAULTS = {
  url = "http://127.0.0.1:3879",
  doubleTapAlt = true,
  notify = true,
  sound = "Glass",
  label = nil,
  go = nil,
  slots = nil,
  onChange = nil,
  overlayWidth = 960,
  app = "Super Terminal",
  windowTitle = "^(.-) | Super Terminal$",
}

local KIND_TEXT = {
  permission = "needs approval", question = "has a question", plan = "plan to review",
  done = "finished", idle = "waiting for you", error = "stopped with an error", notice = "needs you",
}
local TAP_MAX, DOUBLE_GAP = 0.30, 0.40
local SETTINGS_KEY = "SuperTerminal.desktops"
local PROJECT_TOPIC = "project"

local function isProject(item)
  return type(item) == "table" and item.topic == PROJECT_TOPIC and type(item.key) == "string"
    and not (item.origin and item.origin.connection)
end

local function needsYou(item)
  return type(item) == "table" and type(item.data) == "table" and item.data.state == "needs_input"
end

local function whereText(item)
  local o = item.origin or {}
  local parts = { o.connectionName or (o.connection and ("connection " .. o.connection)) or "local" }
  if o.terminalTitle then table.insert(parts, o.terminalTitle) end
  return table.concat(parts, " · ")
end

local function call(fn, ...)
  if type(fn) ~= "function" then return nil end
  local ok, result = pcall(fn, ...)
  if ok then return result end
  print("SuperTerminal: callback failed: " .. tostring(result))
  return nil
end

function obj:init()
  self.items, self.projects, self.pending = {}, {}, {}
  self.reqId, self.retry = 0, 1
  self.seenDesktop = hs.settings.get(SETTINGS_KEY) or {}
  self.winSlug = {}
  self.overlayVisible = false
  self.notifyQueue = {}
  self.tapDownAt, self.tapDirty, self.lastTap = nil, false, 0
end

function obj:_slugOf(win)
  local title = win and win:title() or ""
  local name = title:match(self.config.windowTitle)
  if not name then return nil end
  for slug, p in pairs(self.projects) do
    if p.name == name then return slug end
  end
  return name
end

function obj:_desktopOf(win)
  local ok, spaces = pcall(hs.spaces.windowSpaces, win)
  local sid = ok and type(spaces) == "table" and spaces[1]
  if not sid then return nil end
  local screen = win:screen() or hs.screen.mainScreen()
  for n, id in ipairs(hs.spaces.spacesForScreen(screen) or {}) do
    if id == sid then return n end
  end
  return nil
end

function obj:_remember(slug, n)
  if slug and n and self.seenDesktop[slug] ~= n then
    self.seenDesktop[slug] = n
    hs.settings.set(SETTINGS_KEY, self.seenDesktop)
  end
end

function obj:_forgetIfGone(slug)
  for _, s in pairs(self.winSlug) do
    if s == slug then return end
  end
  if self.seenDesktop[slug] then
    self.seenDesktop[slug] = nil
    hs.settings.set(SETTINGS_KEY, self.seenDesktop)
  end
end

function obj:_track(win)
  local id = win and win:id()
  if not id then return end
  local slug, old = self:_slugOf(win), self.winSlug[id]
  self.winSlug[id] = slug
  if old and old ~= slug then self:_forgetIfGone(old) end
  self:_remember(slug, self:_desktopOf(win))
end

function obj:_untrack(win)
  local id = win and win:id()
  local old = id and self.winSlug[id]
  if id then self.winSlug[id] = nil end
  if old then self:_forgetIfGone(old) end
end

function obj:desktopProjects()
  local map = {}
  for slug, n in pairs(self.seenDesktop) do
    if map[n] == nil then map[n] = slug end
  end
  for _, w in ipairs(self.windows and self.windows:getWindows() or {}) do
    local slug = self:_slugOf(w)
    local n = slug and self:_desktopOf(w)
    if n then map[n] = slug end
  end
  return map
end

function obj:_onCurrentDesktop(win)
  local ok, spaces = pcall(hs.spaces.windowSpaces, win)
  return ok and type(spaces) == "table" and hs.fnutils.contains(spaces, hs.spaces.focusedSpace())
end

function obj:_windowFor(slug)
  if type(slug) ~= "string" then return nil end
  local any
  for _, w in ipairs(self.windows:getWindows()) do
    if self:_slugOf(w) == slug then
      if self:_onCurrentDesktop(w) then return w end
      any = any or w
    end
  end
  return any
end

function obj:locate(slug)
  local win = self:_windowFor(slug)
  local desktop = win and self:_desktopOf(win)
  if desktop then self:_remember(slug, desktop) end
  return { desktop = desktop or (slug and self.seenDesktop[slug]), win = win }
end

function obj:_request(namespace, name, data, callback)
  if not self.ws or self.ws:status() ~= "open" then return false end
  self.reqId = self.reqId + 1
  if callback then self.pending[self.reqId] = callback end
  local payload = { namespace = namespace, name = name, id = self.reqId }
  if data ~= nil then payload.data = data end
  self.ws:send(hs.json.encode(payload))
  return true
end

function obj:publish(topic, data)
  return self:_request("bus", "post:publish", { topic = topic, retain = false, data = data })
end

function obj:_connect()
  if self.stopped then return end
  if self.ws then pcall(function() self.ws:close() end) end
  self.pending = {}
  self.ws = hs.websocket.new(self.wsUrl, function(kind, message) self:_onSocket(kind, message) end)
end

function obj:_scheduleReconnect()
  if self.stopped or self.reconnectTimer then return end
  local delay = self.retry
  self.retry = math.min(10, self.retry * 2)
  self.reconnectTimer = hs.timer.doAfter(delay, function()
    self.reconnectTimer = nil
    self:_connect()
  end)
end

function obj:_onSocket(kind, message)
  if kind == "open" then
    self.retry = 1
    self:resync()
  elseif kind == "received" then
    local ok, msg = pcall(hs.json.decode, message)
    if ok and type(msg) == "table" then self:_onMessage(msg) end
  elseif kind == "closed" or kind == "fail" then
    self:_scheduleReconnect()
  end
end

function obj:_onMessage(msg)
  if msg.id and self.pending[msg.id] then
    local cb = self.pending[msg.id]
    self.pending[msg.id] = nil
    cb(msg.data, msg.error)
    return
  end
  local name = msg.name
  if name == "bus-change" then
    self:_onChange(msg.data or {})
  end
end

function obj:resync()
  self:_request("bus", "get:items", nil, function(data)
    if type(data) ~= "table" then return end
    local fresh, projects = {}, {}
    for _, it in ipairs(data.items or {}) do
      if needsYou(it) then fresh[it.id] = it end
      if isProject(it) then projects[it.key] = self:_project(it) end
    end
    self.items, self.projects = fresh, projects
    self:_changed()
  end)
end

function obj:_project(item)
  local d = type(item.data) == "table" and item.data or {}
  return { name = type(d.name) == "string" and d.name or item.key, running = d.running == true }
end

function obj:projectName(slug)
  local p = self.projects[slug]
  if p then return p.name end
  return slug ~= "" and slug or "(unnamed)"
end

function obj:_onChange(change)
  local item = change.item
  if isProject(item) then
    self.projects[item.key] = change.op == "set" and self:_project(item) or nil
  elseif change.op == "set" and item then
    if needsYou(item) then
      local isNew = change.new
      if isNew == nil then isNew = self.items[item.id] == nil end
      self.items[item.id] = item
      if isNew and not item.stale then self:_queueNotify(item) end
    else
      self.items[item.id] = nil
    end
  elseif change.op == "clear" and item then
    self.items[item.id] = nil
  end
  self:_changed()
end

function obj:_changed()
  call(self.config.onChange, self)
  self:_render()
end

function obj:count()
  local live, total = 0, 0
  for _, it in pairs(self.items) do
    total = total + 1
    if not it.stale then live = live + 1 end
  end
  return live, total
end

function obj:_label(desktop, slug)
  return call(self.config.label, desktop, slug)
end

function obj:_sound(desktop, slug)
  local s = self.config.sound
  if type(s) == "function" then return call(s, desktop, slug) end
  return s
end

function obj:_sortedItems(list)
  table.sort(list, function(a, b) return (a.updatedAt or 0) < (b.updatedAt or 0) end)
  return list
end

function obj:_entries()
  local bySlug, orphans = {}, {}
  for _, it in pairs(self.items) do
    local slug = it.origin and it.origin.project
    if type(slug) == "string" and self.projects[slug] then
      bySlug[slug] = bySlug[slug] or {}
      table.insert(bySlug[slug], it)
    else
      table.insert(orphans, it)
    end
  end
  local entries = {}
  for slug, p in pairs(self.projects) do
    local loc = self:locate(slug)
    table.insert(entries, {
      slug = slug, desktop = loc.desktop, win = loc.win, running = p.running,
      items = self:_sortedItems(bySlug[slug] or {}),
    })
  end
  table.sort(entries, function(a, b)
    local da, db = a.desktop or 1000, b.desktop or 1000
    if da ~= db then return da < db end
    if (#a.items > 0) ~= (#b.items > 0) then return #a.items > 0 end
    return a.slug:lower() < b.slug:lower()
  end)
  return entries, self:_sortedItems(orphans)
end

function obj:_model()
  local now = os.time()
  local entries, orphans = self:_entries()
  local rows = {}
  local function itemRows(list)
    for _, it in ipairs(list) do
      table.insert(rows, {
        type = "item", id = it.id, kind = it.data.kind or "notice",
        title = it.data.title or it.topic, detail = it.data.detail or "",
        where = whereText(it), stale = it.stale and true or false,
        age = math.max(0, now - math.floor((it.updatedAt or 0) / 1000)),
      })
    end
  end
  local function where(e)
    return e.desktop and ("desktop " .. e.desktop) or (e.win and "open" or "not open")
  end
  local slots = call(self.config.slots)
  self._slots = type(slots) == "table" and slots or {}
  local onSlot, taken, digit = {}, {}, 0
  local function slotKey(i, slot)
    if slot.key == nil then return i <= 9 and tostring(i) or nil end
    return slot.key and tostring(slot.key):lower() or nil
  end
  for i, slot in ipairs(self._slots) do taken[slotKey(i, slot) or ""] = true end
  local function nextDigit()
    repeat digit = digit + 1 until not taken[tostring(digit)]
    return digit <= 9 and tostring(digit) or nil
  end
  for i, slot in ipairs(self._slots) do
    local e
    for _, entry in ipairs(entries) do
      if entry.slug == slot.slug then e = entry end
    end
    local name = slot.name or ("Project " .. i)
    local loc = "nothing open"
    if e then
      onSlot[e.slug] = true
      loc = (self:projectName(e.slug) ~= name and (self:projectName(e.slug) .. " · ") or "") .. where(e)
    end
    table.insert(rows, {
      type = "project", id = "s:" .. i, slug = name, key = slotKey(i, slot), label = slot.label,
      where = loc, running = e and e.running or false, count = e and #e.items or 0,
    })
    if e then itemRows(e.items) end
  end
  local open = 0
  for _, e in ipairs(entries) do
    if e.win then open = open + 1 end
    if not onSlot[e.slug] and e.win then
      table.insert(rows, {
        type = "project", id = "p:" .. e.slug, slug = self:projectName(e.slug), key = nextDigit(),
        label = self:_label(e.desktop, e.slug), where = where(e), running = e.running, count = #e.items,
      })
      itemRows(e.items)
    elseif not onSlot[e.slug] then
      for _, it in ipairs(e.items) do table.insert(orphans, it) end
    end
  end
  orphans = self:_sortedItems(orphans)
  if #orphans > 0 then
    table.insert(rows, { type = "project", id = "other", slug = "Other sessions", where = "", count = #orphans })
    itemRows(orphans)
  end
  local live, total = self:count()
  local notes = {}
  if total > live then
    table.insert(notes, "🔌 " .. (total - live) .. " from unreachable connections (may be out of date)")
  end
  if not self.ws or self.ws:status() ~= "open" then
    table.insert(notes, "⚠ not connected to Super Terminal at " .. self.config.url)
  end
  return { rows = rows, notes = notes, summary = live .. " waiting · " .. open .. " open" }
end

function obj:_render()
  if self.overlay and self.overlayVisible then
    self.overlay:evaluateJavaScript("window.render(" .. hs.json.encode(self:_model()) .. ")")
  end
end

function obj:_overlayFrame(height)
  local s = hs.screen.mainScreen():frame()
  local w = self.config.overlayWidth
  return { x = s.x + (s.w - w) / 2, y = s.y + s.h * 0.1, w = w, h = height or 240 }
end

function obj:showOverlay()
  if not self.overlay then return end
  self.prevWindow = hs.window.frontmostWindow()
  self.overlayVisible = true
  self:_render()
  self.overlay:show()
  self.overlay:bringToFront(true)
  local w = self.overlay:hswindow()
  if w then w:focus() end
  self:resync()
end

function obj:hideOverlay(restoreFocus)
  if not self.overlayVisible then return end
  self.overlayVisible = false
  self.overlay:hide()
  if restoreFocus and self.prevWindow then self.prevWindow:focus() end
  self.prevWindow = nil
end

function obj:toggleOverlay()
  if self.overlayVisible then self:hideOverlay(true) else self:showOverlay() end
end

function obj:jumpToProject(slug, after)
  if type(slug) ~= "string" then return end
  local loc = self:locate(slug)
  local delay = 0.05
  if loc.desktop and self.config.go then
    call(self.config.go, loc.desktop)
    delay = 0.35
  end
  hs.timer.doAfter(delay, function()
    local win = loc.win or self:_windowFor(slug)
    if not win then
      hs.alert.show(self:projectName(slug) .. " isn't open in a window")
      return
    end
    win:focus()
    if after then hs.timer.doAfter(0.05, after) end
  end)
end

function obj:jumpToItem(item)
  if not item then return end
  local o = item.origin or {}
  if not o.project then return end
  self:jumpToProject(o.project, function()
    if o.terminal then self:publish("ui/focus", { terminal = o.terminal, connection = o.connection }) end
  end)
end

function obj:_flushNotifications()
  self.notifyTimer = nil
  local batch = self.notifyQueue
  self.notifyQueue = {}
  if #batch == 0 then return end
  if #batch == 1 then
    local it = batch[1]
    local slug = (it.origin or {}).project
    local desktop = slug and self:locate(slug).desktop
    local label = self:_label(desktop, slug)
    local name = slug and self:projectName(slug) or whereText(it)
    hs.notify.new(function() self:jumpToItem(self.items[it.id] or it) end, {
      title = (label and (label .. " · ") or "") .. name .. " — Claude " .. (KIND_TEXT[it.data.kind] or "needs you"),
      subTitle = it.data.title or "",
      informativeText = (it.data.detail or "") .. "  (" .. whereText(it) .. ")",
      soundName = self:_sound(desktop, slug),
      withdrawAfter = 15,
    }):send()
  else
    local lines = {}
    for _, it in ipairs(batch) do
      local slug = (it.origin or {}).project
      table.insert(lines, (slug and self:projectName(slug) or whereText(it)) .. ": " .. (KIND_TEXT[it.data.kind] or "needs you"))
    end
    hs.notify.new(function() self:showOverlay() end, {
      title = #batch .. " sessions need you",
      informativeText = table.concat(lines, "\n"),
      soundName = self:_sound(nil, nil),
      withdrawAfter = 15,
    }):send()
  end
end

function obj:_queueNotify(item)
  if not self.config.notify then return end
  table.insert(self.notifyQueue, item)
  if self.notifyTimer then self.notifyTimer:stop() end
  self.notifyTimer = hs.timer.doAfter(1.2, function() self:_flushNotifications() end)
end

function obj:menuItems()
  local entries, orphans = self:_entries()
  local out = {}
  local function add(list, name)
    for _, it in ipairs(list) do
      table.insert(out, {
        title = (it.stale and "🔌 " or "🔔 ") .. name .. " — " .. (KIND_TEXT[it.data.kind] or "needs you") .. ": " .. (it.data.title or ""),
        fn = function() self:jumpToItem(self.items[it.id] or it) end,
      })
    end
  end
  for _, e in ipairs(entries) do add(e.items, self:projectName(e.slug)) end
  add(orphans, "other")
  table.insert(out, { title = "Super Terminal projects…    ⌥⌥", fn = function() self:showOverlay() end })
  table.insert(out, { title = "-" })
  return out
end

function obj:noteHotkey()
  self.tapDirty, self.lastTap = true, 0
end

function obj:_onTap(e)
  if e:getType() == hs.eventtap.event.types.keyDown then
    self.tapDirty = true
    return false
  end
  local f = e:getFlags()
  local onlyAlt = f.alt and not (f.cmd or f.ctrl or f.shift)
  local none = not (f.alt or f.cmd or f.ctrl or f.shift)
  local now = hs.timer.secondsSinceEpoch()
  if onlyAlt and not self.tapDownAt then
    self.tapDownAt, self.tapDirty = now, false
  elseif none and self.tapDownAt then
    local held = now - self.tapDownAt
    self.tapDownAt = nil
    if held < TAP_MAX and not self.tapDirty then
      if now - self.lastTap < DOUBLE_GAP then
        self.lastTap = 0
        hs.timer.doAfter(0, function() self:toggleOverlay() end)
      else
        self.lastTap = now
      end
    else
      self.lastTap = 0
    end
  elseif not onlyAlt and not none then
    self.tapDownAt, self.lastTap = nil, 0
  end
  return false
end

function obj:bindHotkeys(mapping)
  hs.spoons.bindHotkeysToSpec({ toggle = function() self:toggleOverlay() end }, mapping)
  return self
end

function obj:_createOverlay()
  local uc = hs.webview.usercontent.new("superterminal")
  uc:setCallback(function(msg)
    local b = msg.body or {}
    if b.action == "close" then
      self:hideOverlay(true)
    elseif b.action == "jump" then
      self:hideOverlay(false)
      if b.kind == "item" then
        self:jumpToItem(self.items[b.id])
      elseif type(b.id) == "string" and b.id:sub(1, 2) == "p:" then
        self:jumpToProject(b.id:sub(3), nil)
      elseif type(b.id) == "string" and b.id:sub(1, 2) == "s:" then
        local slot = (self._slots or {})[tonumber(b.id:sub(3))]
        if slot then call(slot.go) end
      end
    elseif b.action == "height" and b.height then
      self.overlay:frame(self:_overlayFrame(math.min(math.ceil(b.height) + 2, hs.screen.mainScreen():frame().h * 0.8)))
    end
  end)
  local f = io.open(hs.spoons.resourcePath("overlay.html"), "r")
  local html = f and f:read("*a") or "<p>overlay.html missing</p>"
  if f then f:close() end
  self.overlay = hs.webview.new(self:_overlayFrame(240), { developerExtrasEnabled = false }, uc)
    :windowStyle({ "borderless" })
    :allowTextEntry(true)
    :transparent(true)
    :shadow(true)
    :level(hs.drawing.windowLevels.modalPanel)
    :behaviorAsLabels({ "canJoinAllSpaces", "transient" })
    :html(html)
  self.overlay:windowCallback(function(action, _, state)
    if action == "focusChange" and state == false and self.overlayVisible then self:hideOverlay(false) end
  end)
end

function obj:start(config)
  self.config = {}
  for k, v in pairs(DEFAULTS) do self.config[k] = v end
  for k, v in pairs(config or {}) do self.config[k] = v end
  self.stopped = false
  local base = self.config.url:gsub("/+$", "")
  self.wsUrl = base:gsub("^http", "ws") .. "/ws"

  self.windows = hs.window.filter.new(false):setAppFilter(self.config.app, {})
  self.windows:subscribe({
    hs.window.filter.windowCreated, hs.window.filter.windowFocused,
    hs.window.filter.windowTitleChanged, hs.window.filter.windowInCurrentSpace,
  }, function(win)
    self:_track(win)
    self:_changed()
  end)
  self.windows:subscribe(hs.window.filter.windowDestroyed, function(win)
    self:_untrack(win)
    self:_changed()
  end)
  for _, w in ipairs(self.windows:getWindows()) do self:_track(w) end

  self:_createOverlay()

  if self.config.doubleTapAlt then
    self.tap = hs.eventtap.new({ hs.eventtap.event.types.flagsChanged, hs.eventtap.event.types.keyDown },
      function(e) return self:_onTap(e) end):start()
    self.tapGuard = hs.timer.doEvery(5, function()
      if self.tap and not self.tap:isEnabled() then self.tap:start() end
    end)
  end

  self.wake = hs.caffeinate.watcher.new(function(ev)
    if ev == hs.caffeinate.watcher.systemDidWake or ev == hs.caffeinate.watcher.screensDidUnlock then
      if not (self.ws and self.ws:status() == "open") then self:_connect() end
      hs.timer.doAfter(3, function() self:resync() end)
      hs.timer.doAfter(12, function() self:resync() end)
    end
  end):start()

  self.poll = hs.timer.doEvery(60, function()
    if self.ws and self.ws:status() == "open" then self:resync() end
  end)

  self:_connect()
  return self
end

function obj:stop()
  self.stopped = true
  for _, key in ipairs({ "tap", "tapGuard", "wake", "poll", "reconnectTimer", "notifyTimer" }) do
    if self[key] then pcall(function() self[key]:stop() end) end
    self[key] = nil
  end
  if self.windows then self.windows:unsubscribeAll(); self.windows = nil end
  if self.ws then pcall(function() self.ws:close() end); self.ws = nil end
  if self.overlay then self.overlay:delete(); self.overlay = nil end
  self.overlayVisible = false
  return self
end

return obj
