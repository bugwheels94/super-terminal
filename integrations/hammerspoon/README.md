# SuperTerminal.spoon

A Hammerspoon overlay for [Super Terminal](../../README.md).

- **⌥⌥** (double-tap) toggles the overlay: one row per project (desktop, running, waiting count),
  plus one line per Claude session that needs you (local or devpod).
- **1–9** jump to a project (its first waiting session if any), **↑↓ ⏎** or click to pick a row, **Esc** closes.
- A jump focuses the project's window, then the session's terminal. Projects that aren't open
  open in the window on your current desktop.
- You get a notification for each new waiting session. Clicking it jumps there.

## Install

```sh
super-terminal-headless install-claude-hooks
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
  onChange = nil,           -- function(spoon), e.g. to update a menu bar
})
spoon.SuperTerminal:bindHotkeys({ toggle = { { "ctrl", "alt" }, "space" } })
```

`desktop` is the number of the desktop showing the project's window (from its title
`<project> | Super Terminal`).

Methods: `showOverlay`, `hideOverlay`, `toggleOverlay`, `count`, `menuItems`, `desktopProjects` (desktop → project), `jumpToProject`,
`publish`, `noteHotkey`, `stop`.

## Limits

- No password-protected servers.
- Devpods need a `super-terminal-headless` release that includes the message bus.
