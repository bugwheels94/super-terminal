# SuperTerminal.spoon

A Hammerspoon overlay for [Super Terminal](../../README.md).

- **⌥⌥** (double-tap) toggles the overlay: one row per project open in a Super Terminal window
  (desktop, running, waiting count), plus one line per Claude session that needs you (local or
  devpod). Sessions of projects that aren't open are listed under "Other sessions".
- **1–9** (or the slots' own keys) jump to a project (its first waiting session if any), **↑↓ ⏎** or click to pick a row, **Esc** closes.
- A jump switches to the project's desktop, focuses its window, then the session's terminal
  (`ui/focus`). Sessions whose project isn't open in a window can't be jumped to.
- You get a notification for each new waiting session. Clicking it jumps there.

## Install

With the Claude Code hook and [ProjectDesktops.spoon](ProjectDesktops.spoon/README.md)
(a desktop per project and role, whose keys the overlay then uses):

```sh
curl -fsSL https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh | sh -s -- --no-binary --claude-hooks --hammerspoon
```

This installs Hammerspoon if needed, copies both spoons to `~/.hammerspoon/Spoons/` and keeps
a block that starts them in `~/.hammerspoon/init.lua`. Configs that already load the spoons
themselves are left alone.

Or by hand, with the hook from `install.sh --no-binary --claude-hooks`:

```sh
cp -R SuperTerminal.spoon ~/.hammerspoon/Spoons/
```

```lua
-- ~/.hammerspoon/init.lua
hs.loadSpoon("SuperTerminal")
spoon.SuperTerminal:start()
```

Turn on *System Settings › Desktop & Dock › switch to a Space with open windows*.

## Options

```lua
spoon.SuperTerminal:start({
  url = "http://127.0.0.1:3879",
  doubleTapAlt = true,
  notify = true,
  sound = "Glass",          -- or function(desktop, slug)
  label = nil,              -- function(desktop, slug) → prefix text
  go = nil,                 -- function(desktop): switch desktops yourself
  slots = nil,              -- function() → { {name, label, slug, go, key}, ... }: your own slots, on overlay keys 1..n unless they have a key
  windowTitle = "^(.-) | Super Terminal$",  -- Lua pattern: a hub window's title → project name
  onChange = nil,           -- function(spoon), e.g. to update a menu bar
})
spoon.SuperTerminal:bindHotkeys({ toggle = { { "ctrl", "alt" }, "space" } })
```

`desktop` is the number of the desktop showing the project's window (from its title
`<project> | Super Terminal`).

Methods: `showOverlay`, `hideOverlay`, `toggleOverlay`, `count`, `menuItems`, `desktopProjects` (desktop → project),
`projectName` (project → display name), `jumpToProject`, `publish`, `noteHotkey`, `stop`.

It only uses the [bus protocol](../../docs/bus-protocol.md), so it works with any hub that implements it.

## Limits

- No password-protected servers.
- Devpods need a `super-terminal-headless` release that includes the message bus.
