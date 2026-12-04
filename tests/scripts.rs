//! uninstall.sh must never take more than what it asked about.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SNIPPET: &str = "# >>> lazy autostart >>>\necho hi\n# <<< lazy autostart <<<\n";

fn home(tag: &str) -> PathBuf {
    let h = std::env::temp_dir().join(format!("lazy-uninstall-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(h.join(".local/state/lazy")).unwrap();
    fs::write(h.join(".local/state/lazy/work.log"), "log").unwrap();
    h
}

fn uninstall(home: &Path, args: &[&str]) {
    let out = Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/uninstall.sh"))
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn nothing_is_deleted_without_a_yes() {
    let h = home("ask");
    let rc = format!("a=1\n{SNIPPET}b=2\n");
    fs::write(h.join(".zshrc"), &rc).unwrap();
    uninstall(&h, &[]);
    assert!(h.join(".local/state/lazy/work.log").exists());
    assert_eq!(fs::read_to_string(h.join(".zshrc")).unwrap(), rc);
    let _ = fs::remove_dir_all(h);
}

#[test]
fn yes_removes_only_the_snippet() {
    let h = home("yes");
    let broken = "a=1\n# >>> lazy autostart >>>\nb=2\n";
    fs::write(h.join(".bashrc"), broken).unwrap();
    fs::write(h.join("dotfile"), [b"# caf\xe9\n", SNIPPET.as_bytes(), b"b=2\n"].concat()).unwrap();
    std::os::unix::fs::symlink("dotfile", h.join(".zshrc")).unwrap();
    uninstall(&h, &["--yes"]);
    assert_eq!(fs::read_to_string(h.join(".bashrc")).unwrap(), broken);
    assert_eq!(fs::read(h.join(".zshrc")).unwrap(), b"# caf\xe9\nb=2\n");
    assert!(fs::symlink_metadata(h.join(".zshrc")).unwrap().is_symlink());
    assert!(!h.join(".local/state/lazy").exists());
    let _ = fs::remove_dir_all(h);
}

#[test]
fn logs_stay_while_sessions_run() {
    let h = home("running");
    let bin = h.join(".local/bin/lazy");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    // A session that won't end.
    fs::write(&bin, "#!/bin/sh\n[ \"$1\" = ls ] && echo '○ work  detached'\nexit 0\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    uninstall(&h, &["--yes"]);
    assert!(!bin.exists());
    assert!(h.join(".local/state/lazy/work.log").exists());
    let _ = fs::remove_dir_all(h);
}
