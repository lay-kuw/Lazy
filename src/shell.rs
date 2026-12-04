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
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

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
            // `${X-}`, not `$X`: the rc file may have turned on `set -u`.
            let mut body = String::new();
            let mut first = true;
            if opts.ssh {
                body.push_str("      if [ -n \"${SSH_TTY-}\" ]; then\n        lazy --autostart && exit\n");
                first = false;
            }
            if opts.local {
                body.push_str(if first { "      if" } else { "      elif" });
                body.push_str(
                    " [ -z \"${SSH_TTY-}\" ] && [ -z \"${SSH_CONNECTION-}\" ] && [ -z \"${TMUX-}\" ] \\\n          \
                     && [ \"${TERM_PROGRAM-}\" != vscode ] && [ \"${TERMINAL_EMULATOR-}\" != JetBrains-JediTerm ]; then\n",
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
if [ -z \"${{LAZY-}}\" ] && [ -z \"${{LAZY_NO_AUTOSTART-}}\" ] && [ -t 0 ] && [ -t 1 ] && command -v lazy >/dev/null 2>&1; then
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
    let text = fs::read(rc_file(shell)?).ok()?;
    let text = String::from_utf8_lossy(&text);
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
    fs::read(p).is_ok_and(|t| String::from_utf8_lossy(&t).contains(&snip))
}

/// What saving these choices means, line by line.
pub fn summary(opts: Autostart) -> [(&'static str, &'static str); 2] {
    [
        ("SSH login", if opts.ssh { "opens lazy; leaving it logs you out" } else { "a plain shell, as usual" }),
        (
            "Local terminal",
            match (opts.local, opts.local_close) {
                (false, _) => "a plain shell, as usual",
                (true, false) => "opens lazy; leaving it goes back to the shell",
                (true, true) => "opens lazy; leaving it closes the window",
            },
        ),
    ]
}

/// Makes a bash login file read ~/.bashrc.
pub const BASH_LOGIN_LINE: &str = "[ -f ~/.bashrc ] && . ~/.bashrc";

/// Login shells (SSH, and every terminal on macOS) make bash read a login
/// file instead of ~/.bashrc. Returns that file if it doesn't load ~/.bashrc,
/// so the snippet would never run there.
pub fn login_file_to_fix(shell: &str, opts: Autostart) -> Option<PathBuf> {
    if shell != "bash" || !(opts.ssh || (opts.local && cfg!(target_os = "macos"))) {
        return None;
    }
    bash_login_gap(&crate::sys::home_dir()?)
}

fn bash_login_gap(home: &Path) -> Option<PathBuf> {
    // Bash reads only the first of these that exists.
    let Some(file) =
        [".bash_profile", ".bash_login", ".profile"].map(|f| home.join(f)).into_iter().find(|p| p.exists())
    else {
        return Some(home.join(".bash_profile"));
    };
    let mentions = |p: &Path, what: &str| {
        let text = fs::read(p).unwrap_or_default();
        String::from_utf8_lossy(&text).lines().any(|l| !l.trim_start().starts_with('#') && l.contains(what))
    };
    let profile = home.join(".profile");
    let loads = mentions(&file, ".bashrc")
        || (file != profile && mentions(&file, "/.profile") && mentions(&profile, ".bashrc"));
    if loads { None } else { Some(file) }
}

/// Add the snippet. Only called after the user explicitly confirmed.
pub fn install(shell: &str, opts: Autostart) -> Result<PathBuf, String> {
    let path = rc_file(shell).ok_or("unknown shell")?;
    install_in(&path, &snippet(shell, opts)?)?;
    Ok(path)
}

fn install_in(path: &Path, snip: &str) -> Result<(), String> {
    let old = match fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("cannot read {}: {e}", crate::sys::tilde(path))),
    };
    // An older snippet is replaced by the current one.
    let mut text = strip_block(&old).map_err(|e| format!("{}: {e}", crate::sys::tilde(path)))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if !text.is_empty() {
        if !text.ends_with(b"\n") {
            text.push(b'\n');
        }
        text.push(b'\n');
    }
    text.extend_from_slice(snip.as_bytes());
    crate::sys::write_atomic(path, &text).map_err(|e| format!("cannot write {}: {e}", crate::sys::tilde(path)))
}

/// Remove the snippet between the markers. Only called after confirmation.
pub fn uninstall(shell: &str) -> Result<PathBuf, String> {
    let path = rc_file(shell).ok_or("unknown shell")?;
    let text = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", crate::sys::tilde(&path)))?;
    let out = strip_block(&text).map_err(|e| format!("{}: {e}", crate::sys::tilde(&path)))?;
    crate::sys::write_atomic(&path, &out).map_err(|e| format!("cannot write {}: {e}", crate::sys::tilde(&path)))?;
    Ok(path)
}

/// The file without our snippet. Works on bytes, as rc files can be in any
/// encoding. Refuses when the markers don't pair up: guessing where the
/// snippet ends could take the user's own lines with it.
fn strip_block(text: &[u8]) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut open = None;
    for (i, line) in text.split_inclusive(|b| *b == b'\n').enumerate() {
        let word = line.trim_ascii_end();
        let (begin, end) = (word == MARK_BEGIN.as_bytes(), word == MARK_END.as_bytes());
        if (begin && open.is_some()) || (end && open.is_none()) {
            return Err(format!(
                "unpaired lazy marker on line {}; fix it by hand (nothing changed)",
                open.unwrap_or(i + 1)
            ));
        }
        if begin {
            open = Some(i + 1);
            // Drop the blank line we added in front of the block.
            if out.ends_with(b"\n\n") {
                out.pop();
            }
        } else if end {
            open = None;
        } else if open.is_none() {
            out.extend_from_slice(line);
        }
    }
    match open {
        Some(n) => Err(format!("unpaired lazy marker on line {n}; fix it by hand (nothing changed)")),
        None => Ok(out),
    }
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
                assert!(s.contains("[ -z \"${LAZY-}\" ]"));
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
        assert!(s.contains("elif") && s.contains("TERM_PROGRAM-}\" != vscode"));
        // Local, back to the shell: no exit after lazy.
        assert!(s.contains("        lazy --autostart=stay\n"));
        let s = snippet("zsh", LOCAL_CLOSE).unwrap();
        assert!(!s.contains("-n \"${SSH_TTY-}\""));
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
        let out = strip_block(rc.as_bytes()).unwrap();
        assert_eq!(out, b"alias ll='ls -l'\nexport X=1\n");
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lazy-shell-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn unpaired_markers_change_nothing() {
        let d = dir("markers");
        let rc = d.join(".zshrc");
        let snip = snippet("zsh", SSH).unwrap();
        for bad in [
            format!("a=1\n{MARK_BEGIN}\nb=2\n"),
            format!("a=1\n{MARK_END}\nb=2\n"),
            format!("{MARK_BEGIN}\nb=2\n{snip}c=3\n"),
        ] {
            fs::write(&rc, &bad).unwrap();
            assert!(install_in(&rc, &snip).is_err());
            assert_eq!(fs::read_to_string(&rc).unwrap(), bad);
        }
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn install_keeps_everything_else() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("keep");
        // Not UTF-8, private, and a symlink into a dotfiles directory.
        let (real, rc) = (d.join("dotfiles-zshrc"), d.join(".zshrc"));
        let old = b"# caf\xe9\nexport X=1\n";
        fs::write(&real, old).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &rc).unwrap();

        install_in(&rc, &snippet("zsh", SSH).unwrap()).unwrap();
        install_in(&rc, &snippet("zsh", BOTH).unwrap()).unwrap();
        let text = fs::read(&rc).unwrap();
        assert!(text.starts_with(old));
        assert_eq!(strip_block(&text).unwrap(), old);
        assert!(fs::symlink_metadata(&rc).unwrap().is_symlink());
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2, "a temporary file was left behind");

        // Can't be read (here: a directory): an error, not an empty file.
        assert!(install_in(&d, "x").is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn finds_login_files_that_skip_bashrc() {
        let d = dir("login");
        assert_eq!(bash_login_gap(&d), Some(d.join(".bash_profile")));
        fs::write(d.join(".profile"), "[ -f ~/.bashrc ] && . ~/.bashrc\n").unwrap();
        assert_eq!(bash_login_gap(&d), None);
        fs::write(d.join(".bash_profile"), "# not ~/.bashrc\nexport A=1\n").unwrap();
        assert_eq!(bash_login_gap(&d), Some(d.join(".bash_profile")));
        fs::write(d.join(".bash_profile"), ". ~/.profile\n").unwrap();
        assert_eq!(bash_login_gap(&d), None);
        let _ = fs::remove_dir_all(d);
    }

    /// The guards must hold up in shells that reject unset variables.
    #[test]
    fn snippets_work_with_set_u() {
        for o in [SSH, BOTH, LOCAL_CLOSE] {
            // Run every condition, without needing a terminal or lazy itself.
            let s = snippet("bash", o)
                .unwrap()
                .replace("[ -t 0 ] && [ -t 1 ] && command -v lazy >/dev/null 2>&1", "true")
                .replace("case $- in", "case i in");
            for sh in ["bash", "zsh"] {
                let mut cmd = std::process::Command::new(sh);
                cmd.args(["-uc", &format!("lazy() {{ echo started; return 1; }}\n{s}")])
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin");
                if o.ssh {
                    cmd.env("SSH_TTY", "/dev/x");
                }
                let Ok(out) = cmd.output() else { continue };
                assert!(out.stderr.is_empty(), "{sh}: {}", String::from_utf8_lossy(&out.stderr));
                assert_eq!(out.stdout, b"started\n", "{sh}");
            }
        }
    }
}
