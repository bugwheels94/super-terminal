//! Shell integration: hooks loaded into zsh, bash and fish that mark where each prompt
//! starts and where a command's output starts and ends, with the standard OSC 133
//! sequences (`ESC ] 133 ; A|C|D[;exit] BEL`). The terminal view uses the marks to jump
//! between commands and copy a command's output.
//!
//! The user's own startup files still run: the hooks are added after them, the way
//! VS Code's integration does it. Set `SUPER_TERMINAL_SHELL_INTEGRATION=0` (globally or
//! in a terminal's environment variables) to start shells untouched.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tracing::warn;

const OPT_OUT: &str = "SUPER_TERMINAL_SHELL_INTEGRATION";
/// The user's own ZDOTDIR, while ours is in place.
const USER_ZDOTDIR: &str = "ST_USER_ZDOTDIR";

const ZSHENV: &str = r#"# Super Terminal shell integration (generated; changes are overwritten).
# Runs the user's own startup files, then adds hooks that mark prompts and output.
__st_dir=$ZDOTDIR
ZDOTDIR=${ST_USER_ZDOTDIR:-$HOME}
[[ -f $ZDOTDIR/.zshenv ]] && builtin source $ZDOTDIR/.zshenv
# The user's .zshenv may point ZDOTDIR elsewhere: that is where their other files are.
ST_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__st_dir
"#;

const ZPROFILE: &str = r#"# Super Terminal shell integration (generated; changes are overwritten).
ZDOTDIR=$ST_USER_ZDOTDIR
[[ -f $ZDOTDIR/.zprofile ]] && builtin source $ZDOTDIR/.zprofile
ST_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__st_dir
"#;

const ZSHRC: &str = r#"# Super Terminal shell integration (generated; changes are overwritten).
# From here on the user's ZDOTDIR is back (their .zlogin, and nested shells, use it).
ZDOTDIR=$ST_USER_ZDOTDIR
builtin unset ST_USER_ZDOTDIR __st_dir
[[ -f $ZDOTDIR/.zshrc ]] && builtin source $ZDOTDIR/.zshrc
[[ $ZDOTDIR == $HOME ]] && builtin unset ZDOTDIR

if [[ -o interactive && -z $__st_hooks ]]; then
  __st_hooks=1
  __st_running=
  # First in line: sees the command's exit status, and marks the prompt before other
  # hooks print parts of it.
  __st_precmd() {
    local code=$?
    [[ -n $__st_running ]] && builtin printf '\e]133;D;%s\a' $code
    __st_running=
    builtin printf '\e]133;A\a'
    return $code
  }
  __st_preexec() {
    __st_running=1
    builtin printf '\e]133;C\a'
  }
  precmd_functions=(__st_precmd ${precmd_functions:#__st_precmd})
  preexec_functions=(${preexec_functions:#__st_preexec} __st_preexec)
fi
"#;

const BASHRC: &str = r#"# Super Terminal shell integration (generated; changes are overwritten).
# Started with --rcfile, so read what bash would have read instead.
[ -f "$HOME/.bashrc" ] && . "$HOME/.bashrc"

if [[ $- == *i* && -z $__st_hooks ]]; then
  __st_hooks=1
  __st_precmd() {
    local code=$?
    # The view ignores an end mark that has no output mark before it (empty line).
    printf '\e]133;D;%s\a' "$code"
    printf '\e]133;A\a'
    return $code
  }
  if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND=(__st_precmd "${PROMPT_COMMAND[@]}")
  else
    PROMPT_COMMAND="__st_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
  fi
  # PS0 (bash 4.4+) is printed after a command is read, before it runs. Older bash
  # (macOS's 3.2) has no output mark: the view takes output to start after the prompt.
  if (( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) )); then
    PS0="${PS0}\e]133;C\a"
  fi
fi
"#;

const FISH: &str = r#"# Super Terminal shell integration (generated; changes are overwritten).
# (fish 4 marks prompts itself too; the view ignores repeated marks.)
if status is-interactive; and not set -q __st_hooks
    set -g __st_hooks 1
    function __st_prompt --on-event fish_prompt
        printf '\e]133;A\a'
    end
    function __st_preexec --on-event fish_preexec
        printf '\e]133;C\a'
    end
    function __st_postexec --on-event fish_postexec
        printf '\e]133;D;%s\a' $status
    end
end
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shell {
    Zsh,
    Bash,
    Fish,
}

fn shell_kind(shell_path: &str) -> Option<Shell> {
    let name = Path::new(shell_path).file_name()?.to_str()?;
    let name = name.trim_start_matches('-');
    let name = name.strip_suffix(".exe").unwrap_or(name);
    match name {
        "zsh" => Some(Shell::Zsh),
        "bash" => Some(Shell::Bash),
        "fish" => Some(Shell::Fish),
        _ => None,
    }
}

fn integration_dir() -> PathBuf {
    crate::config::config_dir().join("shell-integration")
}

/// Write the scripts (only when their content changed, so running shells reading them
/// never see a half-written file).
fn write_scripts(dir: &Path) -> std::io::Result<()> {
    let zsh_dir = dir.join("zsh");
    std::fs::create_dir_all(&zsh_dir)?;
    let files: [(PathBuf, &str); 5] = [
        (zsh_dir.join(".zshenv"), ZSHENV),
        (zsh_dir.join(".zprofile"), ZPROFILE),
        (zsh_dir.join(".zshrc"), ZSHRC),
        (dir.join("bashrc"), BASHRC),
        (dir.join("integration.fish"), FISH),
    ];
    for (path, content) in files {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(content) {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, content)?;
            std::fs::rename(&tmp, &path)?;
        }
    }
    Ok(())
}

/// What to add to a shell's command line and environment to load the hooks.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Pure part: how to start `shell_path` with the scripts in `dir`, given the
/// environment it will get. `None` for shells without integration, or when opted out.
fn plan(shell_path: &str, env: &HashMap<String, String>, dir: &Path, home: &str) -> Option<Launch> {
    if cfg!(windows) || env.get(OPT_OUT).is_some_and(|v| v == "0" || v == "false") {
        return None;
    }
    let path = |p: PathBuf| p.to_string_lossy().into_owned();
    match shell_kind(shell_path)? {
        Shell::Zsh => {
            let ours = path(dir.join("zsh"));
            // Started from an integrated shell (e.g. a dev server run in a terminal):
            // the user's directory is the one saved before ours replaced it.
            let user = match env.get("ZDOTDIR") {
                Some(z) if *z == ours => env.get(USER_ZDOTDIR).cloned(),
                Some(z) if !z.is_empty() => Some(z.clone()),
                _ => None,
            }
            .unwrap_or_else(|| home.to_string());
            Some(Launch {
                args: vec![],
                env: vec![("ZDOTDIR".into(), ours), (USER_ZDOTDIR.into(), user)],
            })
        }
        Shell::Bash => Some(Launch {
            args: vec!["--rcfile".into(), path(dir.join("bashrc"))],
            env: vec![],
        }),
        Shell::Fish => {
            let script = path(dir.join("integration.fish")).replace('\\', "\\\\").replace('\'', "\\'");
            Some(Launch {
                args: vec!["--init-command".into(), format!("source '{script}'")],
                env: vec![],
            })
        }
    }
}

/// How to start `shell_path` with the hooks loaded (nothing if not supported, opted
/// out, or the scripts can't be written).
pub fn launch(shell_path: &str, env: &HashMap<String, String>) -> Launch {
    let dir = integration_dir();
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(launch) = plan(shell_path, env, &dir, &home) else {
        return Launch::default();
    };
    match write_scripts(&dir) {
        Ok(()) => launch,
        Err(e) => {
            warn!(error = %e, dir = %dir.display(), "Could not write shell integration scripts; starting the shell without them");
            Launch::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn plans_per_shell() {
        let dir = Path::new("/cfg/si");
        let zsh = plan("/bin/zsh", &env(&[]), dir, "/home/me").unwrap();
        assert!(zsh.args.is_empty());
        assert_eq!(
            zsh.env,
            vec![("ZDOTDIR".into(), "/cfg/si/zsh".into()), (USER_ZDOTDIR.into(), "/home/me".into())]
        );
        // The user's own ZDOTDIR is kept for their files.
        let custom = plan("zsh", &env(&[("ZDOTDIR", "/home/me/.config/zsh")]), dir, "/home/me").unwrap();
        assert_eq!(custom.env[1].1, "/home/me/.config/zsh");
        // Inherited from an integrated shell: not ours, the saved one.
        let nested = plan(
            "zsh",
            &env(&[("ZDOTDIR", "/cfg/si/zsh"), (USER_ZDOTDIR, "/home/me/z")]),
            dir,
            "/home/me",
        )
        .unwrap();
        assert_eq!(nested.env[1].1, "/home/me/z");

        let bash = plan("/opt/homebrew/bin/bash", &env(&[]), dir, "/home/me").unwrap();
        assert_eq!(bash.args, vec!["--rcfile", "/cfg/si/bashrc"]);
        let fish = plan("/usr/bin/fish", &env(&[]), Path::new("/it's"), "/h").unwrap();
        assert_eq!(fish.args, vec!["--init-command", r"source '/it\'s/integration.fish'"]);

        assert_eq!(plan("/bin/sh", &env(&[]), dir, "/h"), None);
        assert_eq!(plan("powershell.exe", &env(&[]), dir, "/h"), None);
        assert_eq!(plan("/bin/zsh", &env(&[(OPT_OUT, "0")]), dir, "/h"), None);
    }

    #[test]
    fn writes_scripts_once() {
        let dir = std::env::temp_dir().join(format!("st-si-test-{}", std::process::id()));
        write_scripts(&dir).unwrap();
        let zshrc = dir.join("zsh/.zshrc");
        assert_eq!(std::fs::read_to_string(&zshrc).unwrap(), ZSHRC);
        let before = std::fs::metadata(&zshrc).unwrap().modified().unwrap();
        write_scripts(&dir).unwrap();
        assert_eq!(std::fs::metadata(&zshrc).unwrap().modified().unwrap(), before);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
