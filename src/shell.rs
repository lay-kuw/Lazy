//! Opt-in shell integration: show the lazy menu when a terminal opens.
//!
//! Two independent triggers, chosen in `lazy config` → Auto Start:
//!   * SSH logins (`$SSH_TTY`); leaving lazy logs out
//!   * local terminals (no SSH); leaving lazy either goes back to the shell
//!     or closes the window
//!
//! The snippet only runs when *all* of these hold:
//!   * the shell is interactive (`$-` contains `i`)
//!   * stdin and stdout are terminals (scp / sftp / rsync / `ssh host cmd` are untouched)
//!   * we are not already inside lazy (`$LAZY`)
//!   * the user didn't opt out for this shell (`LAZY_NO_AUTOSTART=1`)
//!
//! Local terminals built into editors (VS Code and its forks, JetBrains)
//! and terminals already inside tmux are skipped.

use std::fs;
use std::path::PathBuf;

pub const MARK_BEGIN: &str = "# >>> lazy autostart >>>";
pub const MARK_END: &str = "# <<< lazy autostart <<<";
/// Machine-readable line inside the block recording the choices.
const OPTS_PREFIX: &str = "# lazy-autostart:";

/// Where the menu shows up, and what leaving it does locally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Autostart {
    pub ssh: bool,
    pub local: bool,
    /// Local terminals: leaving lazy closes the window instead of going
    /// back to the shell.
    pub local_close: bool,
}

impl Default for Autostart {
    fn default() -> Self {
        Autostart { ssh: true, local: false, local_close: false }
    }
}

impl Autostart {
    pub fn any(&self) -> bool {
        self.ssh || self.local
    }

    fn tag(&self) -> String {
        let mut v = Vec::new();
        if self.ssh {
            v.push("ssh");
        }
        if self.local {
            v.push(if self.local_close { "local-close" } else { "local" });
        }
        v.join(" ")
    }

    fn from_tag(t: &str) -> Autostart {
        let w: Vec<&str> = t.split_whitespace().collect();
        Autostart {
            ssh: w.contains(&"ssh"),
            local: w.contains(&"local") || w.contains(&"local-close"),
            local_close: w.contains(&"local-close"),
        }
    }
}

pub fn detect() -> String {
    let sh = std::env::var("SHELL").unwrap_or_default();
    let base = sh.rsplit('/').next().unwrap_or("");
    match base {
        "zsh" | "bash" | "fish" => base.to_string(),
        _ => "bash".to_string(),
    }
}

pub fn snippet(shell: &str, opts: Autostart) -> Result<String, String> {
    let tag = opts.tag();
    match shell {
        "bash" | "zsh" | "sh" => {
            let mut body = String::new();
            let mut first = true;
            if opts.ssh {
                body.push_str("      if [ -n \"$SSH_TTY\" ]; then\n        lazy --autostart && exit\n");
                first = false;
            }
            if opts.local {
                body.push_str(if first { "      if" } else { "      elif" });
                body.push_str(
                    " [ -z \"$SSH_TTY\" ] && [ -z \"$SSH_CONNECTION\" ] && [ -z \"$TMUX\" ] \\\n          \
                     && [ \"$TERM_PROGRAM\" != vscode ] && [ \"$TERMINAL_EMULATOR\" != JetBrains-JediTerm ]; then\n",
                );
                let cmd = if opts.local_close { "lazy --autostart && exit" } else { "lazy --autostart=stay" };
                body.push_str(&format!("        {cmd}\n"));
            }
            body.push_str("      fi ;;\n");
            Ok(format!(
                "{MARK_BEGIN}
{OPTS_PREFIX} {tag}
# Show the lazy session menu when a terminal opens (see `lazy config` → Auto Start).
# Press ! in the menu for a plain shell, or start the shell with LAZY_NO_AUTOSTART=1.
if [ -z \"$LAZY\" ] && [ -z \"$LAZY_NO_AUTOSTART\" ] && [ -t 0 ] && [ -t 1 ] && command -v lazy >/dev/null 2>&1; then
  case $- in
    *i*)
{body}  esac
fi
{MARK_END}
"
            ))
        }
        "fish" => {
            let mut body = String::new();
            let mut first = true;
            if opts.ssh {
                body.push_str("    if set -q SSH_TTY\n        lazy --autostart; and exit\n");
                first = false;
            }
            if opts.local {
                body.push_str(if first { "    if" } else { "    else if" });
                body.push_str(
                    " not set -q SSH_TTY; and not set -q SSH_CONNECTION; and not set -q TMUX; \
                     and test \"$TERM_PROGRAM\" != vscode; and test \"$TERMINAL_EMULATOR\" != JetBrains-JediTerm\n",
                );
                let cmd = if opts.local_close { "lazy --autostart; and exit" } else { "lazy --autostart=stay" };
                body.push_str(&format!("        {cmd}\n"));
            }
            body.push_str("    end\n");
            Ok(format!(
                "{MARK_BEGIN}
{OPTS_PREFIX} {tag}
# Show the lazy session menu when a terminal opens (see `lazy config` → Auto Start).
if status is-interactive; and not set -q LAZY; and not set -q LAZY_NO_AUTOSTART; and isatty stdin; and isatty stdout; and command -q lazy
{body}end
{MARK_END}
"
            ))
        }
        other => Err(format!("unsupported shell '{other}' (try bash, zsh or fish)")),
    }
}

/// The choices recorded in the installed snippet. An older snippet without
/// them was SSH only.
pub fn installed(shell: &str) -> Option<Autostart> {
    let text = fs::read_to_string(rc_file(shell)?).ok()?;
    let start = text.find(MARK_BEGIN)?;
    let block = &text[start..];
    let tag = block.lines().find_map(|l| l.strip_prefix(OPTS_PREFIX));
    Some(tag.map(Autostart::from_tag).unwrap_or_default())
}

/// The rc file the snippet belongs in.
pub fn rc_file(shell: &str) -> Option<PathBuf> {
    let home = crate::sys::home_dir()?;
    Some(match shell {
        "zsh" => {
            let zdot = std::env::var_os("ZDOTDIR").map(PathBuf::from).unwrap_or(home);
            zdot.join(".zshrc")
        }
        "bash" => home.join(".bashrc"),
        "fish" => {
            let cfg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
            cfg.join("fish/config.fish")
        }
        _ => return None,
    })
}

/// Installed with these choices, exactly as this version would write it.
pub fn is_current(shell: &str, opts: Autostart) -> bool {
    let (Some(p), Ok(snip)) = (rc_file(shell), snippet(shell, opts)) else { return false };
    fs::read_to_string(p).is_ok_and(|t| t.contains(&snip))
}

/// Append the snippet. Only called after the user explicitly confirmed.
pub fn install(shell: &str, opts: Autostart) -> Result<PathBuf, String> {
    let path = rc_file(shell).ok_or("unknown shell")?;
    let snip = snippet(shell, opts)?;
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    // An older snippet is replaced by the current one.
    if text.contains(MARK_BEGIN) {
        text = strip_block(&text);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push('\n');
    text.push_str(&snip);
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Remove the snippet between the markers. Only called after confirmation.
pub fn uninstall(shell: &str) -> Result<PathBuf, String> {
    let path = rc_file(shell).ok_or("unknown shell")?;
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let out = strip_block(&text);
    fs::write(&path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

pub fn strip_block(text: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in text.split_inclusive('\n') {
        if line.trim_end() == MARK_BEGIN {
            skipping = true;
            // Drop the blank line we added in front of the block.
            if out.ends_with("\n\n") {
                out.pop();
            }
            continue;
        }
        if skipping {
            if line.trim_end() == MARK_END {
                skipping = false;
            }
            continue;
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH: Autostart = Autostart { ssh: true, local: false, local_close: false };
    const BOTH: Autostart = Autostart { ssh: true, local: true, local_close: false };
    const LOCAL_CLOSE: Autostart = Autostart { ssh: false, local: true, local_close: true };

    #[test]
    fn snippets_have_guards() {
        for sh in ["bash", "zsh"] {
            for o in [SSH, BOTH, LOCAL_CLOSE] {
                let s = snippet(sh, o).unwrap();
                assert!(s.contains("*i*"));
                assert!(s.contains("[ -z \"$LAZY\" ]"));
                assert!(s.contains("[ -t 0 ]"));
            }
        }
        assert!(snippet("fish", BOTH).unwrap().contains("is-interactive"));
        assert!(snippet("tcsh", SSH).is_err());
    }

    #[test]
    fn snippet_follows_the_choices() {
        let s = snippet("zsh", SSH).unwrap();
        assert!(s.contains("SSH_TTY") && !s.contains("TERM_PROGRAM"));
        let s = snippet("zsh", BOTH).unwrap();
        assert!(s.contains("elif") && s.contains("TERM_PROGRAM\" != vscode"));
        // Local, back to the shell: no exit after lazy.
        assert!(s.contains("        lazy --autostart=stay\n"));
        let s = snippet("zsh", LOCAL_CLOSE).unwrap();
        assert!(!s.contains("-n \"$SSH_TTY\""));
        assert!(s.contains("        lazy --autostart && exit\n"));
    }

    #[test]
    fn choices_round_trip() {
        for o in [SSH, BOTH, LOCAL_CLOSE] {
            assert_eq!(Autostart::from_tag(&o.tag()), o);
        }
    }

    /// The snippets must be valid shell.
    #[test]
    fn snippets_parse() {
        for o in [SSH, BOTH, LOCAL_CLOSE] {
            for (sh, flag) in [("sh", "-n"), ("bash", "-n"), ("zsh", "-n")] {
                let Ok(out) =
                    std::process::Command::new(sh).arg(flag).arg("-c").arg(snippet("zsh", o).unwrap()).output()
                else {
                    continue;
                };
                assert!(out.status.success(), "{sh}: {}", String::from_utf8_lossy(&out.stderr));
            }
            if let Ok(out) =
                std::process::Command::new("fish").arg("-n").arg("-c").arg(snippet("fish", o).unwrap()).output()
            {
                assert!(out.status.success(), "fish: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
    }

    #[test]
    fn strip_removes_only_block() {
        let rc = format!("alias ll='ls -l'\n\n{}export X=1\n", snippet("bash", BOTH).unwrap());
        let out = strip_block(&rc);
        assert_eq!(out, "alias ll='ls -l'\nexport X=1\n");
    }
}
