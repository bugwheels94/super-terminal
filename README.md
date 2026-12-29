<h1 align="center">
  <img src="src-tauri/icons/icon.png" width="80" /><br/>
  Super Terminal
</h1>

<p align="center">
  <strong>A terminal manager that remembers everything so you don't have to.</strong><br/>
  Restore terminals after reboot. Run multi-service projects with one click. Access from any machine over LAN.
</p>

<p align="center">
  <a href="https://github.com/bugwheels94/super-terminal/releases/latest">Download</a> ·
  <a href="#installation">Install</a> ·
  <a href="#features">Features</a>
</p>

---

<p align="center">
  <img src="action.gif" alt="Super Terminal in action" width="800" />
</p>

## Features

- **Session restoration** — terminals and their screens and scrollback survive reboots (macOS and Linux servers)
- **Folders remembered** — a terminal reopens in the folder you left it in (macOS and Linux servers; one with startup commands keeps the folder it had when you added them)
- **Project workspaces** — group related terminals together, launch everything with one click
- **Startup commands** — auto-run commands like `git config --user.name` when opening a project
- **Environment variables** — set once per project, never type them again
- **Clone terminals** — duplicate with same cwd, env vars, and settings
- **Themes** — apply any theme from [Windows Terminal Themes](https://windowsterminalthemes.dev/)
- **Multiline input** — double-click any terminal to enter multiline commands (curl, etc.)
- **Shell scripts** — save frequent commands and execute with a click
- **LAN access** — run headless on a server, use from any browser on your network
- **Oh My Zsh compatible**

## Installation

### Desktop App

Available for **macOS** (Apple Silicon), **Linux**, and **Windows**.

| Method | Command |
|--------|---------|
| **Homebrew** (macOS) | `brew install bugwheels94/super-terminal/super-terminal --cask` |
| **Shell script** (macOS) | `curl -fsSL https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh \| sh` |
| **Direct download** | [Latest Release](https://github.com/bugwheels94/super-terminal/releases/latest) |

<details>
<summary>macOS: "app is damaged" warning fix</summary>

```bash
sudo xattr -d com.apple.quarantine /Applications/Super\ Terminal.app
```
</details>

### Headless Server

For remote machines, servers, or running without a GUI.

| Method | Command |
|--------|---------|
| **Shell script** | `curl -fsSL https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh \| sh -s -- --headless` |
| **Homebrew** | `brew install bugwheels94/super-terminal/super-terminal-headless` |
| **Direct download** | [Latest Release](https://github.com/bugwheels94/super-terminal/releases/latest) |

### Extras

`install.sh` also sets up the optional integrations, each behind a flag. Without
`--headless` or `--no-binary` it also installs the desktop app on macOS (skipped when it is
already there) and the headless server on Linux.

```bash
curl -fsSL https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh | sh -s -- --claude-hooks --hammerspoon
```

| Flag | |
|------|---|
| `--headless` | Installs the [headless server](#headless-server) instead of the desktop app. |
| `--claude-hooks` | Adds the [Claude Code hook](#message-bus) to `~/.claude/settings.json` (other hooks kept, backup in `settings.json.super-terminal-backup`). Needs `jq` or `python3`. |
| `--remove-claude-hooks` | Removes it. Remote connections then stop adding it. |
| `--hammerspoon` | macOS: installs [Hammerspoon](https://www.hammerspoon.org) and starts [SuperTerminal.spoon](integrations/hammerspoon/README.md) (overlay) and [ProjectDesktops.spoon](integrations/hammerspoon/ProjectDesktops.spoon/README.md) (a desktop per project and role, with their shortcuts) from `~/.hammerspoon/init.lua`. |
| `--no-binary` | Installs neither the desktop app nor the headless server. |

## Usage

**Desktop:** Launch Super Terminal from your Applications folder or start menu.

**Headless:**

```bash
super-terminal-headless
# Open http://localhost:3879 in your browser
```

## Configuration

Config file: **`~/.config/super-terminal/config`** (YAML)

```yaml
port: 3879
host: 127.0.0.1
```

Override via CLI flags or environment variables:

```bash
# CLI flags
super-terminal-headless --port 4000 --host 0.0.0.0

# Environment variables
SUPER_TERMINAL_PORT=4000 SUPER_TERMINAL_HOST=0.0.0.0 super-terminal-headless
```

## Message bus

Programs publish JSON to the server on their own machine. The desktop app also shows
items from connected remotes (devpods) and refreshes them after a reconnect.

- **Item** (has a key): kept until it's cleared, its `--pid` exits, its `--ttl` ends, or its terminal exits.
- **Event** (no key): delivered only to current listeners (e.g. `ui/focus`).

```bash
super-terminal-headless publish ci/deploy -k staging -d '{"state":"needs_input","title":"approve deploy"}'
super-terminal-headless publish ci/deploy -k staging --clear
```

| HTTP (header `X-ST-Token`, from `~/.config/super-terminal/bus-token`) | |
|---|---|
| `POST /bus/publish` | `{topic, key?, data, retain?, clear?, ttl?, pid?, terminal?}` |
| `GET /bus/items?topic=agent/%23` | current items (`*` one level, `#` the rest) |
| `POST /bus/hook/claude` | Claude Code hook payload |
| `POST /bus/hook/agent` | any agent: `{agent, session, event: needs\|clear\|end, kind?, detail?, prompt?, title?, cwd?}` |

WebSocket namespace `bus`: `get:items`, then `bus-change` broadcasts; `post:publish`. Clients
should only rely on the [bus protocol](docs/bus-protocol.md), so either side can be replaced.

**Agents:** each session that needs you (approval, question, plan, done, error) becomes an item
under `agent/<agent>`, for subscribers such as the overlay below.
- Claude Code: a hook in `~/.claude/settings.json`, added with
  [`install.sh --claude-hooks`](#extras). Remote hosts with Claude Code get it when the app
  connects (after each install or update of the remote server, else when it's missing), unless
  auto-install is off or it was removed with `--remove-claude-hooks`.
- Other agents or scripts: post to `/bus/hook/agent`; `prompt` becomes the session's title, and
  `kind` is `permission`, `question`, `plan`, `done`, `idle`, `error` or `notice`.

**Hammerspoon:** [SuperTerminal.spoon](integrations/hammerspoon/README.md): ⌥⌥ overlay of all projects and waiting sessions.

**Sinks** (optional, for scripts that can't keep a WebSocket open): run a command per change.
Configure in `~/.config/super-terminal/config` and restart Super Terminal:

```yaml
bus:
  sinks:
    - command: ~/notify.sh
      topics: ["agent/#"]   # default: all
      when: new             # new | changed | all
      timeoutMs: 5000
```

The command gets the change as JSON on stdin (`{op: "set"|"clear", item}` or `{op: "event", event}`)
and `BUS_OP`, `BUS_TOPIC`, `BUS_KEY`, `BUS_ID`, `BUS_STATE` in its environment.

## Development

```bash
npm install                          # Install dependencies
npm run tauri dev                    # Dev mode (Tauri + Vite)
npm run tauri build                  # Build desktop app
cargo build --release -p super-terminal  # Build headless server
```

**Zig 0.17** is needed to build on macOS and Linux (`brew install zig`, or [ziglang.org](https://ziglang.org/download/)). The server keeps each terminal's screen in [libghostty-vt](https://github.com/ghostty-org/ghostty), Ghostty's terminal emulator as a C library. `crates/ghostty-vt-sys` downloads a pinned, checksummed release and builds it with Zig on the first build. Terminals are restored from its snapshots, so a restart brings back exactly the screen you left, including programs like Claude Code that redraw in place. Windows builds don't use it yet: their terminals start empty after a restart.

**macOS signing.** Ad-hoc signed builds lose macOS permissions (Accessibility, Input Monitoring) on every update, and so do programs started from their terminals. Releases are signed with a fixed self-signed certificate when the `MACOS_CERTIFICATE` (base64 `.p12`) and `MACOS_CERTIFICATE_PASSWORD` secrets are set. To sign a local build with it: `APPLE_SIGNING_IDENTITY="<certificate name>" npm run tauri build`.

## License

MIT
