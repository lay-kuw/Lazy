//! Opt-in shell integration: show the lazy menu on interactive SSH logins.
//!
//! The snippet only runs when *all* of these hold:
//!   * the shell is interactive (`$-` contains `i`)
//!   * we are on an SSH connection with a terminal (`$SSH_TTY`)
//!   * stdin and stdout are terminals (scp / sftp / rsync / `ssh host cmd` are untouched)
//!   * we are not already inside lazy (`$LAZY`)
//!   * the user didn't opt out for this login (`LAZY_NO_AUTOSTART=1`)

use std::fs;
use std::path::PathBuf;

pub const MARK_BEGIN: &str = "# >>> lazy autostart >>>";
pub const MARK_END: &str = "# <<< lazy autostart <<<";

pub fn detect() -> String {
    let sh = std::env::var("SHELL").unwrap_or_default();
    let base = sh.rsplit('/').next().unwrap_or("");
    match base {
        "zsh" | "bash" | "fish" => base.to_string(),
        _ => "bash".to_string(),
    }
}

pub fn snippet(shell: &str) -> Result<String, String> {
    let posix = format!(
        "{MARK_BEGIN}
# Show the lazy session menu on interactive SSH logins; leaving lazy logs out.
# Press ! in the menu for a plain shell, or log in with LAZY_NO_AUTOSTART=1.
if [ -n \"$SSH_TTY\" ] && [ -z \"$LAZY\" ] && [ -z \"$LAZY_NO_AUTOSTART\" ] && [ -t 0 ] && [ -t 1 ]; then
  case $- in
    *i*) command -v lazy >/dev/null 2>&1 && lazy --autostart && exit ;;
  esac
fi
{MARK_END}
"
    );
    match shell {
        "bash" | "zsh" | "sh" => Ok(posix),
        "fish" => Ok(format!(
            "{MARK_BEGIN}
# Show the lazy session menu on interactive SSH logins; leaving lazy logs out.
if status is-interactive; and set -q SSH_TTY; and not set -q LAZY; and not set -q LAZY_NO_AUTOSTART; and isatty stdin; and isatty stdout
    command -q lazy; and lazy --autostart; and exit
end
{MARK_END}
"
        )),
        other => Err(format!("unsupported shell '{other}' (try bash, zsh or fish)")),
    }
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

/// Installed, and the same as the snippet this version would write.
pub fn is_current(shell: &str) -> bool {
    let (Some(p), Ok(snip)) = (rc_file(shell), snippet(shell)) else { return false };
    fs::read_to_string(p).is_ok_and(|t| t.contains(&snip))
}

pub fn is_installed(shell: &str) -> bool {
    rc_file(shell).and_then(|p| fs::read_to_string(p).ok()).is_some_and(|t| t.contains(MARK_BEGIN))
}

/// Append the snippet. Only called after the user explicitly confirmed.
pub fn install(shell: &str) -> Result<PathBuf, String> {
    let path = rc_file(shell).ok_or("unknown shell")?;
    let snip = snippet(shell)?;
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

    #[test]
    fn snippets_have_guards() {
        for sh in ["bash", "zsh"] {
            let s = snippet(sh).unwrap();
            assert!(s.contains("SSH_TTY"));
            assert!(s.contains("*i*"));
            assert!(s.contains("[ -z \"$LAZY\" ]"));
            assert!(s.contains("[ -t 0 ]"));
        }
        assert!(snippet("fish").unwrap().contains("is-interactive"));
        assert!(snippet("tcsh").is_err());
    }

    #[test]
    fn strip_removes_only_block() {
        let rc = format!("alias ll='ls -l'\n\n{}export X=1\n", snippet("bash").unwrap());
        let out = strip_block(&rc);
        assert_eq!(out, "alias ll='ls -l'\nexport X=1\n");
    }
}
