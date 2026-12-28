# Runs on the remote host inside the SSH session that also carries the port forward.
# Placeholders (__PORT__, ...) are filled in by the local server. Output lines starting
# with ST_STAGE / ST_RESULT / ST_ERROR are read by the local server; everything else
# is just shown in the login terminal.
PORT=__PORT__
VERSION=__VERSION__
# Build hash (git commit) of the desktop app; the remote binary should match it.
EXPECTED_BUILD=__BUILD__
AUTO_INSTALL=__AUTO_INSTALL__
# 1 when the user asked to reinstall: run the install command from the README and
# restart the server on the new binary.
REINSTALL=__REINSTALL__
# Remembers which app build we last tried to install for, so a build without a
# matching release (e.g. a dev build) doesn't download on every connect.
INSTALL_MARKER="$HOME/.config/super-terminal/install-attempt"
INSTALLER_URL=https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh
RELEASES_URL=https://github.com/bugwheels94/super-terminal/releases

stage() { echo "ST_STAGE $*"; }
fail() { echo "ST_ERROR $*"; exit 1; }

# Build hash of a binary, from `--version` output like "super-terminal 1.2.3 (abc123)".
# Empty for older releases.
build_of() {
	"$1" --version 2>/dev/null | sed -n 's/.*(\([0-9A-Za-z._-]*\)).*/\1/p' | head -n 1
}

# Installed binary, preferring one that matches the app's build.
find_bin() {
	first=""
	for candidate in \
		"$(command -v super-terminal-headless 2>/dev/null)" \
		"$HOME/.local/bin/super-terminal-headless" \
		/usr/local/bin/super-terminal-headless \
		/opt/homebrew/bin/super-terminal-headless \
		/home/linuxbrew/.linuxbrew/bin/super-terminal-headless; do
		if [ -n "$candidate" ] && [ -x "$candidate" ]; then
			[ -z "$first" ] && first="$candidate"
			if [ "$(build_of "$candidate")" = "$EXPECTED_BUILD" ]; then
				echo "$candidate"
				return 0
			fi
		fi
	done
	[ -n "$first" ] && echo "$first" && return 0
	return 1
}

download() {
	if command -v curl >/dev/null 2>&1; then
		curl -fsSL "$1"
	elif command -v wget >/dev/null 2>&1; then
		wget -qO- "$1"
	else
		return 1
	fi
}

# Tag of the latest release ("v1.2.3"), from where github.com redirects /releases/latest.
# Not the GitHub API: it allows 60 requests an hour per IP, which hosts sharing an
# outbound address (dev boxes behind NAT) easily use up.
latest_tag() {
	if command -v curl >/dev/null 2>&1; then
		curl -fsSLI -o /dev/null -w '%{url_effective}' "$RELEASES_URL/latest" 2>/dev/null
	else
		wget -q -S --max-redirect=0 -O /dev/null "$RELEASES_URL/latest" 2>&1 | sed -n 's/^ *Location: *//p'
	fi | sed -n 's#.*/tag/\([^/[:space:]]*\).*#\1#p' | head -n 1
}

# Run the downloaded installer, pinned to release $1 if given. Its last output line is
# kept for the error message: the login terminal's output is gone once we give up.
run_installer() {
	if [ -n "$1" ]; then
		out=$(echo "$installer" | VERSION="$1" sh -s -- --headless 2>&1)
	else
		out=$(echo "$installer" | sh -s -- --headless 2>&1)
	fi
	status=$?
	echo "$out"
	INSTALL_ERROR=$(echo "$out" | grep -v '^[[:space:]]*$' | tail -n 1)
	return $status
}

# Install the latest release (the install command from the README).
install_latest() {
	run_installer "$(latest_tag)" || fail "Installing super-terminal-headless failed: $INSTALL_ERROR"
}

install_bin() {
	[ "$AUTO_INSTALL" = 1 ] || fail "super-terminal-headless is not installed on $(hostname) and auto-install is off"
	stage "Installing super-terminal-headless"
	installer=$(download "$INSTALLER_URL") || fail "Could not download the installer (curl or wget with internet access is required)"
	# Prefer the version matching this app; fall back to the latest release. Dev builds
	# keep the placeholder version 0.1.0 (CI sets the real one), which has no release.
	if [ "$VERSION" != 0.1.0 ] && run_installer "v$VERSION"; then
		return 0
	fi
	install_latest
}

# Claude Code on this host reports to the bus through a hook in ~/.claude/settings.json,
# added by the installer's --claude-hooks step: after every install or update here (so a
# changed hook command takes over), else only when the hook is missing. Skipped without
# Claude Code, with auto-install off, or after `install.sh --remove-claude-hooks`. A
# failure is only noted: it never stops the connection.
CLAUDE_HOOKS_OFF="$HOME/.config/super-terminal/claude-hooks-off"
ensure_claude_hook() {
	[ "$AUTO_INSTALL" = 1 ] || return 0
	[ -d "$HOME/.claude" ] || command -v claude >/dev/null 2>&1 || return 0
	[ -e "$CLAUDE_HOOKS_OFF" ] && return 0
	if [ -z "$installer" ] && grep -qF '# super-terminal' "$HOME/.claude/settings.json" 2>/dev/null; then
		return 0
	fi
	stage "Setting up the Claude Code hook"
	if [ -z "$installer" ]; then
		installer=$(download "$INSTALLER_URL") || {
			echo "Note: could not download the installer, so the Claude Code hook was not added"
			return 0
		}
	fi
	echo "$installer" | sh -s -- --no-binary --claude-hooks || echo "Note: adding the Claude Code hook failed"
}

# Stop the running server: newer builds via their state file, older releases (no
# `stop` command) by process name. Its terminals' shells restart.
stop_running_server() {
	"$1" stop >/dev/null 2>&1
	if command -v pkill >/dev/null 2>&1; then
		# Match the binary itself, not any command line that mentions the name.
		pkill -u "$(id -u)" -f '(^|/)super-terminal-headless( |$)' >/dev/null 2>&1
	fi
	sleep 1
}

mkdir -p "$HOME/.config/super-terminal" 2>/dev/null
# The downloaded installer, once an install step below has fetched it.
installer=""

# The server's shells get the server's SSH_AUTH_SOCK. If that is this session's own
# agent socket, it is deleted when the session ends (next reconnect), and ussh and the
# like fail with "error connecting to ssh-agent". So give the server a link instead,
# which every session points at its own agent. Hosts whose login profile already hands
# out such a link (devpods: /var/lib/devpod/ssh/active_ssh_auth_sock) keep theirs.
AGENT_LINK="$HOME/.config/super-terminal/ssh-agent.sock"
if [ -n "$SSH_AUTH_SOCK" ] && [ "$SSH_AUTH_SOCK" != "$AGENT_LINK" ] && [ -S "$SSH_AUTH_SOCK" ] && [ ! -L "$SSH_AUTH_SOCK" ]; then
	ln -sfn "$SSH_AUTH_SOCK" "$AGENT_LINK" && export SSH_AUTH_SOCK="$AGENT_LINK"
fi

BIN=""
if [ "$REINSTALL" = 1 ]; then
	stage "Reinstalling super-terminal-headless"
	echo "Running: curl -fsSL $INSTALLER_URL | sh -s -- --headless"
	installer=$(download "$INSTALLER_URL") || fail "Could not download the installer (curl or wget with internet access is required)"
	install_latest
	BIN=$(find_bin) || fail "super-terminal-headless was installed but cannot be found"
	# Don't auto-update again for this app build.
	echo "$EXPECTED_BUILD" >"$INSTALL_MARKER"
	echo "Installed: $("$BIN" --version 2>/dev/null || echo "$BIN")"
	stage "Restarting super-terminal on port $PORT"
	stop_running_server "$BIN"
fi

BIN=${BIN:-$(find_bin)} || {
	install_bin
	BIN=$(find_bin) || fail "super-terminal-headless was installed but cannot be found"
}

CURRENT_BUILD=$(build_of "$BIN")
if [ "$EXPECTED_BUILD" != unknown ] && [ "$CURRENT_BUILD" != "$EXPECTED_BUILD" ]; then
	if [ "$REINSTALL" != 1 ] && [ "$AUTO_INSTALL" = 1 ] && [ "$(cat "$INSTALL_MARKER" 2>/dev/null)" != "$EXPECTED_BUILD" ]; then
		stage "Updating super-terminal-headless (remote build ${CURRENT_BUILD:-unknown}, app build $EXPECTED_BUILD)"
		echo "$EXPECTED_BUILD" >"$INSTALL_MARKER"
		install_bin
		BIN=$(find_bin) || fail "super-terminal-headless was installed but cannot be found"
		CURRENT_BUILD=$(build_of "$BIN")
	fi
	if [ "$CURRENT_BUILD" != "$EXPECTED_BUILD" ]; then
		echo "Note: no release matches this app's build ($EXPECTED_BUILD); using $BIN (build ${CURRENT_BUILD:-unknown})"
	fi
fi

ensure_claude_hook

stage "Starting super-terminal on port $PORT"
# Replaces a running server that is a different build than $BIN.
OUT=$("$BIN" ensure --port "$PORT" --replace-other-builds 2>&1)
RESULT=$(echo "$OUT" | grep '^ST_RESULT ' | tail -n 1)
if [ -n "$RESULT" ]; then
	echo "$RESULT"
elif echo "$OUT" | grep -q '^ST_ERROR '; then
	echo "$OUT" | grep '^ST_ERROR ' | tail -n 1
	exit 1
else
	# Older release without the `ensure` command (no matching release could be
	# installed): start it the old way.
	if ! { command -v pgrep >/dev/null 2>&1 && pgrep -f super-terminal-headless >/dev/null 2>&1; }; then
		nohup "$BIN" --port "$PORT" >>"$HOME/.config/super-terminal/headless.log" 2>&1 </dev/null &
		sleep 2
	fi
	echo "ST_RESULT {\"status\":\"legacy\",\"port\":$PORT}"
fi

# Keep the session open: the port forward lives as long as this session.
while :; do sleep 3600; done
