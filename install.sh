#!/bin/sh
set -e

REPO="bugwheels94/super-terminal"
BINARY_NAME="super-terminal-headless"
# Override with INSTALL_DIR=...; pin a release with VERSION=v1.2.3.
INSTALL_DIR="${INSTALL_DIR:-/usr/local/bin}"

# Installs the desktop app on macOS (Homebrew cask), and the server, super-terminal-headless,
# on Linux. Flags (curl ... | sh -s -- --claude-hooks --hammerspoon):
#   --headless             install the server instead of the desktop app
#   --claude-hooks         add Super Terminal's hook to ~/.claude/settings.json, so Claude
#                          Code sessions report to the message bus (backup kept)
#   --remove-claude-hooks  remove it (remote connections then stop adding it)
#   --hammerspoon          set up Hammerspoon (macOS): the Super Terminal overlay and project
#                          desktops (desktops, their shortcuts, ~/.hammerspoon/init.lua)
#   --no-binary            install neither, only what the other flags set up
INSTALL=""
HAMMERSPOON=0
CLAUDE_HOOKS=""
for arg in "$@"; do
  case "$arg" in
    --claude-hooks) CLAUDE_HOOKS=add ;;
    --remove-claude-hooks) CLAUDE_HOOKS=remove ;;
    --hammerspoon) HAMMERSPOON=1 ;;
    --headless) INSTALL=headless ;;
    --no-binary) INSTALL=none ;;
    *) echo "Unknown option: $arg"; exit 1 ;;
  esac
done

# Detect OS and architecture
OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m)

case "$OS" in
  linux)
    case "$ARCH" in
      x86_64) TARGET="x86_64-unknown-linux-musl" ;;
      aarch64|arm64) TARGET="aarch64-unknown-linux-musl" ;;
      *) echo "Unsupported architecture: $ARCH"; exit 1 ;;
    esac
    ;;
  darwin)
    case "$ARCH" in
      arm64) TARGET="aarch64-apple-darwin" ;;
      *) echo "Unsupported architecture: $ARCH"; exit 1 ;;
    esac
    ;;
  *)
    echo "Unsupported OS: $OS"
    exit 1
    ;;
esac

# A file of the release: the pinned one, else the latest. github.com redirects
# releases/latest/download to the latest release's file. Not the GitHub API: it allows
# 60 requests an hour per IP, easily used up by hosts sharing an address.
if [ -n "${VERSION:-}" ]; then
  LATEST="$VERSION"
  RELEASE_URL="https://github.com/$REPO/releases/download/$LATEST"
else
  LATEST="latest"
  RELEASE_URL="https://github.com/$REPO/releases/latest/download"
fi

TMPDIR=$(mktemp -d)
trap 'rm -rf "$TMPDIR"' EXIT

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2" || { echo "Error: could not download $1"; exit 1; }
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1" || { echo "Error: could not download $1"; exit 1; }
  else
    echo "Error: curl or wget is required"
    exit 1
  fi
}

# Homebrew's path, empty without it. It may be missing from PATH in a non-login shell.
find_brew() {
  command -v brew && return 0
  for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do
    if [ -x "$b" ]; then echo "$b"; return 0; fi
  done
}

# The desktop app: with Homebrew, else (or for a pinned VERSION) from the release.
# brew must not read stdin: with curl | sh that is the rest of this script.
install_app() {
  for dir in /Applications "$HOME/Applications"; do
    if [ -d "$dir/Super Terminal.app" ]; then
      echo "Super Terminal: installed ($dir/Super Terminal.app)"
      return 0
    fi
  done
  BREW=$(find_brew)
  if [ -n "$BREW" ] && [ -z "${VERSION:-}" ]; then
    echo "Installing Super Terminal with Homebrew..."
    "$BREW" install --cask bugwheels94/super-terminal/super-terminal </dev/null
    echo "If macOS says the app is damaged: sudo xattr -d com.apple.quarantine \"/Applications/Super Terminal.app\""
  else
    echo "Installing Super Terminal $LATEST from GitHub..."
    download "$RELEASE_URL/Super.Terminal_aarch64.app.tar.gz" "$TMPDIR/app.tar.gz"
    APPS=/Applications
    [ -w "$APPS" ] || APPS="$HOME/Applications"
    mkdir -p "$APPS"
    tar xzf "$TMPDIR/app.tar.gz" -C "$APPS"
    echo "Super Terminal installed to $APPS"
  fi
}

install_binary() {
  ASSET="super-terminal-headless-${TARGET}.tar.gz"
  echo "Installing $BINARY_NAME $LATEST for $TARGET..."
  download "$RELEASE_URL/$ASSET" "$TMPDIR/$ASSET"
  tar xzf "$TMPDIR/$ASSET" -C "$TMPDIR"
  chmod +x "$TMPDIR/$BINARY_NAME"

  if [ -d "$INSTALL_DIR" ] && [ -w "$INSTALL_DIR" ]; then
    mv "$TMPDIR/$BINARY_NAME" "$INSTALL_DIR/$BINARY_NAME"
  elif command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
    sudo mkdir -p "$INSTALL_DIR"
    sudo mv "$TMPDIR/$BINARY_NAME" "$INSTALL_DIR/$BINARY_NAME"
  else
    # No write access and no passwordless sudo (e.g. over SSH): install for this user.
    INSTALL_DIR="$HOME/.local/bin"
    mkdir -p "$INSTALL_DIR"
    mv "$TMPDIR/$BINARY_NAME" "$INSTALL_DIR/$BINARY_NAME"
    case ":$PATH:" in
      *":$INSTALL_DIR:"*) ;;
      *) echo "Note: add $INSTALL_DIR to your PATH" ;;
    esac
  fi

  echo "$BINARY_NAME $LATEST installed to $INSTALL_DIR/$BINARY_NAME"
}

# ── Claude Code hook ──────────────────────────────────────────────────────────────
# One command for every hook event. In a Super Terminal terminal it uses the terminal's
# $SUPER_TERMINAL_* variables; elsewhere the local server on the default port with the
# token file; with no server, curl fails in milliseconds and Claude carries on. The
# server turns the events into bus items (crates/super-terminal/src/bus/agent/claude.rs).
CLAUDE_HOOK_COMMAND=$(cat <<'EOF'
curl -s -m 1 -o /dev/null -X POST -H "X-ST-Token: ${SUPER_TERMINAL_BUS_TOKEN:-$(cat "$HOME/.config/super-terminal/bus-token" 2>/dev/null)}" -H 'Content-Type: application/json' --data-binary @- "${SUPER_TERMINAL_URL:-http://127.0.0.1:3879}/bus/hook/claude?pid=$PPID&terminal=${SUPER_TERMINAL_TERMINAL_ID:-}"; true # super-terminal
EOF
)
CLAUDE_HOOK_EVENTS="SessionStart UserPromptSubmit PreToolUse PermissionRequest PermissionDenied PostToolUse PostToolUseFailure Notification Stop StopFailure SessionEnd"
# Left by --remove-claude-hooks: remote connections then don't add the hook again.
CLAUDE_HOOKS_OFF="$HOME/.config/super-terminal/claude-hooks-off"

# Hook entries are ours when their command ends in "# super-terminal". Adding keeps an
# event's entry where it is when it is already exactly ours, otherwise replaces ours (so
# an updated command takes over) at the end; every other hook is kept.
# shellcheck disable=SC2016  # $ belongs to jq/Python, not the shell
CLAUDE_HOOKS_JQ='
def ours: type == "object" and ((.command // "") | tostring | endswith("# super-terminal"));
def mine: {hooks: [{type: "command", command: $cmd, timeout: 5}]};
def ours_in: [.[] | select(type == "object") | .hooks | arrays | .[] | select(ours)];
def without_ours:
  map(if type == "object" and (.hooks | type) == "array" then .hooks |= map(select(ours | not)) else . end)
  | map(select(type != "object" or (.hooks | type) != "array" or (.hooks | length) > 0));
if $mode == "add" then
  .hooks = (if (.hooks | type) == "object" then .hooks else {} end)
  | reduce ($events | split(" "))[] as $e (.;
      (.hooks[$e] | if type == "array" then . else [] end) as $g
      | .hooks[$e] = (if ([$g[] | select(. == mine)] | length) == 1 and ($g | ours_in | length) == 1
          then $g else ($g | without_ours) + [mine] end))
elif (.hooks | type) == "object" then
  .hooks |= (with_entries(if (.value | type) == "array" then .value |= without_ours else . end)
    | with_entries(select((.value | type) != "array" or (.value | length) > 0)))
else . end
'
# shellcheck disable=SC2016  # $ belongs to jq/Python, not the shell
CLAUDE_HOOKS_PY='
import json, sys
path, mode, cmd, events = sys.argv[1:5]
def ours(h): return isinstance(h, dict) and str(h.get("command") or "").endswith("# super-terminal")
def without_ours(groups):
    out = []
    for g in groups:
        if isinstance(g, dict) and isinstance(g.get("hooks"), list):
            g = dict(g, hooks=[h for h in g["hooks"] if not ours(h)])
            if not g["hooks"]: continue
        out.append(g)
    return out
s = json.load(open(path))
hooks = s.get("hooks") if isinstance(s.get("hooks"), dict) else None
if mode == "add":
    hooks = hooks or {}
    mine = {"hooks": [{"type": "command", "command": cmd, "timeout": 5}]}
    for e in events.split():
        groups = hooks.get(e) if isinstance(hooks.get(e), list) else []
        found = [h for g in groups if isinstance(g, dict) and isinstance(g.get("hooks"), list) for h in g["hooks"] if ours(h)]
        if not (groups.count(mine) == 1 and len(found) == 1):
            hooks[e] = without_ours(groups) + [mine]
    s["hooks"] = hooks
elif hooks is not None:
    for e in list(hooks):
        if isinstance(hooks[e], list):
            hooks[e] = without_ours(hooks[e])
            if not hooks[e]: del hooks[e]
print(json.dumps(s, indent=2, ensure_ascii=False))
'

# $1: add or remove.
claude_hooks() {
  SETTINGS="$HOME/.claude/settings.json"
  mkdir -p "$HOME/.claude" "$HOME/.config/super-terminal"
  [ -s "$SETTINGS" ] || echo '{}' >"$TMPDIR/settings.json"
  [ -s "$SETTINGS" ] && cp "$SETTINGS" "$TMPDIR/settings.json"
  if command -v jq >/dev/null 2>&1; then
    jq --arg mode "$1" --arg cmd "$CLAUDE_HOOK_COMMAND" --arg events "$CLAUDE_HOOK_EVENTS" \
      "$CLAUDE_HOOKS_JQ" "$TMPDIR/settings.json" >"$TMPDIR/settings.new" 2>/dev/null \
      || { echo "Error: $SETTINGS is not valid JSON; not touching it"; exit 1; }
    jq -S . "$TMPDIR/settings.json" >"$TMPDIR/a.json"
    jq -S . "$TMPDIR/settings.new" >"$TMPDIR/b.json"
  elif command -v python3 >/dev/null 2>&1 && python3 -c '' >/dev/null 2>&1; then
    python3 -c "$CLAUDE_HOOKS_PY" "$TMPDIR/settings.json" "$1" "$CLAUDE_HOOK_COMMAND" "$CLAUDE_HOOK_EVENTS" >"$TMPDIR/settings.new" 2>/dev/null \
      || { echo "Error: $SETTINGS is not valid JSON; not touching it"; exit 1; }
    python3 -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1])), sort_keys=True))' "$TMPDIR/settings.json" >"$TMPDIR/a.json"
    python3 -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1])), sort_keys=True))' "$TMPDIR/settings.new" >"$TMPDIR/b.json"
  else
    echo "Error: jq or python3 is needed to edit $SETTINGS"
    exit 1
  fi
  if [ "$1" = add ]; then rm -f "$CLAUDE_HOOKS_OFF"; else : >"$CLAUDE_HOOKS_OFF"; fi
  if cmp -s "$TMPDIR/a.json" "$TMPDIR/b.json"; then
    echo "$SETTINGS: Claude Code hook already $([ "$1" = add ] && echo added || echo removed)"
    return 0
  fi
  BACKUP=""
  if [ -s "$SETTINGS" ]; then
    cp "$SETTINGS" "$SETTINGS.super-terminal-backup"
    BACKUP=" (backup: settings.json.super-terminal-backup)"
  fi
  cat "$TMPDIR/settings.new" >"$SETTINGS"
  echo "$SETTINGS: Claude Code hook $([ "$1" = add ] && echo added || echo removed)$BACKUP"
}

# ── Hammerspoon ───────────────────────────────────────────────────────────────────
# The block this script keeps in ~/.hammerspoon/init.lua (replaced on every run).
hammerspoon_block() {
  cat <<'EOF'
-- >>> super-terminal (managed by Super Terminal's install.sh --hammerspoon; changes here are replaced)
-- Options: ~/.hammerspoon/project-desktops.lua returning a table (see ProjectDesktops.spoon's README).
do
  hs.autoLaunch(true)
  hs.accessibilityState(true)
  hs.loadSpoon("SuperTerminal")
  hs.loadSpoon("ProjectDesktops")
  local options = {}
  local file = hs.configdir .. "/project-desktops.lua"
  if hs.fs.attributes(file) then options = dofile(file) or {} end
  if options.superTerminal == nil then options.superTerminal = spoon.SuperTerminal end
  spoon.ProjectDesktops:start(options)
end
-- <<< super-terminal
EOF
}

setup_hammerspoon() {
  if [ "$OS" != darwin ]; then
    echo "Hammerspoon is macOS only: skipped"
    return 0
  fi
  CHANGED=0

  # Hammerspoon itself: with Homebrew when there is one, else the latest release.
  if [ -d /Applications/Hammerspoon.app ] || [ -d "$HOME/Applications/Hammerspoon.app" ]; then
    echo "Hammerspoon: installed"
  else
    BREW=$(find_brew)
    if [ -n "$BREW" ]; then
      echo "Installing Hammerspoon with Homebrew..."
      "$BREW" install --cask hammerspoon </dev/null
    else
      echo "Installing Hammerspoon from GitHub..."
      download "https://api.github.com/repos/Hammerspoon/hammerspoon/releases/latest" "$TMPDIR/hammerspoon.json"
      HS_URL=$(grep -o '"browser_download_url": *"[^"]*\.zip"' "$TMPDIR/hammerspoon.json" | head -n 1 | sed 's/.*"\(https[^"]*\)"$/\1/')
      [ -n "$HS_URL" ] || { echo "Error: no Hammerspoon release to download"; exit 1; }
      download "$HS_URL" "$TMPDIR/hammerspoon.zip"
      ditto -x -k "$TMPDIR/hammerspoon.zip" /Applications
    fi
  fi

  # The spoons of this release. A spoon that is a symlink (a checkout) is left alone.
  download "$RELEASE_URL/super-terminal-hammerspoon.tar.gz" "$TMPDIR/spoons.tar.gz"
  mkdir -p "$TMPDIR/spoons"
  tar xzf "$TMPDIR/spoons.tar.gz" -C "$TMPDIR/spoons"
  SPOONS="$HOME/.hammerspoon/Spoons"
  mkdir -p "$SPOONS"
  for name in SuperTerminal ProjectDesktops; do
    if [ -L "$SPOONS/$name.spoon" ]; then
      echo "$name.spoon: linked to $(readlink "$SPOONS/$name.spoon"), left as is"
    elif diff -rq "$TMPDIR/spoons/$name.spoon" "$SPOONS/$name.spoon" >/dev/null 2>&1; then
      echo "$name.spoon: up to date"
    else
      rm -rf "$SPOONS/$name.spoon"
      cp -R "$TMPDIR/spoons/$name.spoon" "$SPOONS/"
      echo "$name.spoon: installed"
      CHANGED=1
    fi
  done

  # init.lua: add the block, or bring it up to date; nothing else in the file changes.
  INIT="$HOME/.hammerspoon/init.lua"
  BEGIN="-- >>> super-terminal"
  END="-- <<< super-terminal"
  hammerspoon_block >"$TMPDIR/block.lua"
  if [ -f "$INIT" ] && grep -qF -- "$BEGIN" "$INIT"; then
    if ! grep -qF -- "$END" "$INIT"; then
      echo "$INIT: has \"$BEGIN\" without \"$END\", left as is"
    else
      awk -v begin="$BEGIN" -v end="$END" -v block="$TMPDIR/block.lua" '
        index($0, begin) == 1 { while ((getline line < block) > 0) print line; skipping = 1; next }
        skipping && index($0, end) == 1 { skipping = 0; next }
        !skipping
      ' "$INIT" >"$TMPDIR/init.lua"
      if cmp -s "$TMPDIR/init.lua" "$INIT"; then
        echo "$INIT: up to date"
      else
        cp "$INIT" "$INIT.super-terminal-backup"
        cat "$TMPDIR/init.lua" >"$INIT"
        echo "$INIT: updated (backup: init.lua.super-terminal-backup)"
        CHANGED=1
      fi
    fi
  elif [ -f "$INIT" ] && grep -Eq "loadSpoon\\([\"'](SuperTerminal|ProjectDesktops)[\"']\\)" "$INIT"; then
    echo "$INIT: loads the spoons itself, left as is (remove that to use the managed setup)"
  else
    if [ -s "$INIT" ]; then
      cp "$INIT" "$INIT.super-terminal-backup"
      printf '\n' >>"$INIT"
    fi
    cat "$TMPDIR/block.lua" >>"$INIT"
    echo "$INIT: set up"
    CHANGED=1
  fi

  # Focusing a project's window then switches to its desktop.
  if [ "$(defaults read com.apple.dock workspaces-auto-swoosh 2>/dev/null)" != 1 ]; then
    defaults write com.apple.dock workspaces-auto-swoosh -bool true
    killall Dock 2>/dev/null || true
    echo "Turned on: switch to a Space with open windows for the application"
  fi

  if pgrep -x Hammerspoon >/dev/null 2>&1; then
    if [ "$CHANGED" = 1 ]; then
      killall Hammerspoon 2>/dev/null || true
      sleep 1
      open -a Hammerspoon
    fi
  else
    open -a Hammerspoon
  fi
  echo "Hammerspoon is running. If macOS asks, allow it under System Settings > Privacy & Security > Accessibility."
  echo "It sets the desktop shortcuts and warns if there are too few desktops (add them in Mission Control)."
}

if [ -z "$INSTALL" ]; then
  if [ "$OS" = darwin ]; then INSTALL=app; else INSTALL=headless; fi
fi
case "$INSTALL" in
  app) install_app ;;
  headless) install_binary ;;
esac
if [ -n "$CLAUDE_HOOKS" ]; then claude_hooks "$CLAUDE_HOOKS"; fi
if [ "$HAMMERSPOON" = 1 ]; then setup_hammerspoon; fi
