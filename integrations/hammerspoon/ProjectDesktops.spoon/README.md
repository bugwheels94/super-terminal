# ProjectDesktops.spoon

A grid of macOS desktops: one row per project, one desktop per role. The default is 5
projects × Browser, IDE, Terminal = 15 desktops, project 1 on desktops 1–3, project 2 on 4–6, …

- **⌥1 ⌥2 ⌥3 ⌥Q ⌥W** go to a project, on the role you last used there (Terminal at first).
  **Project keys…** in the menu bar menu changes the keys: type them in order, like `1 2 3 q w`.
- **⌃1–⌃3** switch role within the current project.
- **⌃⌥R** renames the current project. Unnamed projects take the name of a Super Terminal
  window on one of their desktops (home role first).
- **Move project** in the menu bar menu reorders the projects: it changes which ⌥ key (and
  overlay key) goes to a project, its menu position and its label. Windows stay where they are,
  so a project keeps its desktops, name and colour, and the desktops' order in Mission Control
  no longer matches the keys.
- The menu bar shows the current project and role (plus waiting sessions with
  SuperTerminal.spoon), with every desktop in its menu.
- A warning appears while an app holds Secure Keyboard Entry (it blocks every hotkey).

Switching is done with macOS's own *Switch to Desktop N* shortcuts, which the spoon sets
for you (⌃⌥⌘1–0 for desktops 1–10, ⌃⌥⌘⇧1–0 for 11–20), so it is instant and needs no
Mission Control animation. macOS doesn't let Hammerspoon add desktops, so a warning on start
says how many to add in Mission Control.

With [SuperTerminal.spoon](../README.md) (`superTerminal` option), the overlay uses the
same keys (without ⌥) for the projects, its rows show their names and colours, and picking one
goes to the project like its ⌥ key does.

## Install

`install.sh --hammerspoon` installs both spoons and starts them from `~/.hammerspoon/init.lua`
(see the [main README](../../../README.md#extras)). Options go in
`~/.hammerspoon/project-desktops.lua`:

```lua
return {
  projects = 4,
  roles = { "Browser", "Code", "Terminal", "Notes" },
}
```

Or by hand:

```lua
hs.loadSpoon("SuperTerminal")
hs.loadSpoon("ProjectDesktops")
spoon.ProjectDesktops:start({ superTerminal = spoon.SuperTerminal })
```

## Options

```lua
spoon.ProjectDesktops:start({
  projects = 5,                         -- rows (hotkeys for the first 9)
  roles = { "Browser", "IDE", "Terminal" },
  homeRole = 3,                         -- role a project opens on until you pick another
  colors = { "🔵", "🟢", "🟠", ... },   -- per project
  sounds = { "Glass", "Ping", ... },    -- per project, for the overlay's notifications
  projectMods = { "alt" },              -- + project key
  projectKeys = { "1", "2", "3", "q", "w", "e", "a", "s", "d" },  -- in order; keys set in the menu win
  roleMods = { "ctrl" },                -- + role number
  rename = { { "ctrl", "alt" }, "r" },  -- false: no rename hotkey
  desktopMods = { { "ctrl", "alt", "cmd" }, { "ctrl", "alt", "cmd", "shift" } },  -- desktops 1–10, 11–20
  setShortcuts = true,                  -- write the Switch to Desktop shortcuts
  desktopWarning = true,                -- warn on start when there are too few desktops
  menubar = true,
  secureInputWarning = true,
  toastSeconds = 1.8,
  superTerminal = nil,                  -- spoon.SuperTerminal, to start the overlay with the projects
  superTerminalOptions = nil,           -- extra options for SuperTerminal:start
})
```

Up to 20 desktops get shortcuts (two sets of `desktopMods`). Project names, last roles,
the project order and keys set in the menu are kept in `hs.settings`.

Methods: `go(project, role)`, `goProject(project)`, `rename(project)`, `nameOf(project)`,
`move(project, position)`, `setProjectKeys("123qw")` (empty: the default), `editProjectKeys`, `syncShortcuts`, `checkDesktops`, `toast(text)`, `refresh`, `stop`.
A `project` is the number of its row of desktops (project 2 = desktops 4–6), whatever ⌥ key
it is on; `position` is its place in the menu (1 = the first key).

Turn on *System Settings › Desktop & Dock › switch to a Space with open windows*
(`install.sh --hammerspoon` does).
