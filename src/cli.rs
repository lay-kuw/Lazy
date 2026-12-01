//! Command line parsing. Kept tiny and hand written so the help screen can
//! look exactly the way we want.

use std::path::PathBuf;

use lexopt::prelude::*;

#[derive(Debug)]
pub enum Command {
    /// `autostart`: started by the shell snippet. `stay`: leaving lazy goes
    /// back to that shell (local terminals) instead of ending it.
    Menu {
        autostart: bool,
        stay: bool,
    },
    Open(String),
    New {
        name: Option<String>,
        layout: Option<String>,
        cwd: Option<PathBuf>,
        detached: bool,
    },
    Attach(Option<String>),
    List,
    Rename {
        old: String,
        new: String,
    },
    Kill {
        name: Option<String>,
        all: bool,
    },
    Settings,
    ConfigPath,
    ConfigCheck,
    ConfigEdit,
    ConfigDefault,
    ShellInit(String, crate::shell::Autostart),
    Help,
    Version,
    Server(ServerArgs),
}

#[derive(Debug, Clone)]
pub struct ServerArgs {
    pub name: String,
    pub layout: String,
    pub cwd: PathBuf,
    pub cols: u16,
    pub rows: u16,
}

/// Words that cannot be used as a bare `lazy <name>` because they are commands.
pub const RESERVED: &[&str] = &[
    "new",
    "n",
    "attach",
    "a",
    "list",
    "ls",
    "rename",
    "kill",
    "rm",
    "config",
    "settings",
    "shell-init",
    "help",
    "version",
    "__server",
];

pub const HELP: &str = "\
✿ lazy — Minimal. Lightweight. Intuitive. Kawaii.

USAGE
  lazy                       open the startup menu
  lazy <name>                attach to <name>, creating it if needed
  lazy new [name] [options]  create a session and attach
      -l, --layout <layout>    single | vertical | horizontal | main-stack | <custom>
      -c, --cwd <dir>          starting directory
      -d, --detached           create without attaching
  lazy attach [name]         attach (default: most recently used session)
  lazy ls                    list sessions
  lazy rename <old> <new>    rename a session
  lazy kill <name>           end a session (--all for every session)
  lazy config                open the settings screen
  lazy config path|check|edit|default
                             show path / validate / open in $EDITOR / print defaults
  lazy shell-init <shell>    print the opt-in autostart snippet (bash, zsh, fish)
      --local                  also in local terminals (leaving lazy: back to the shell)
      --close                  local terminals: leaving lazy closes the window
      --no-ssh                 not on SSH logins

  -h, --help                 show this help
  -V, --version              show the version

INSIDE A SESSION
  Press the prefix key (Ctrl+a by default) and a small menu shows every key
  you can press next. Prefer direct shortcuts? Set keys.style = \"direct\".

CONFIG
  ~/.config/lazy/config.toml  (respects $XDG_CONFIG_HOME)
";

pub fn parse() -> Result<Command, String> {
    parse_from(std::env::args_os().skip(1)).map_err(|e| e.to_string())
}

fn parse_from<I>(args: I) -> Result<Command, lexopt::Error>
where
    I: IntoIterator,
    I::Item: Into<std::ffi::OsString>,
{
    let mut p = lexopt::Parser::from_args(args);
    let first = match p.next()? {
        None => return Ok(Command::Menu { autostart: false, stay: false }),
        Some(a) => a,
    };

    match first {
        Short('h') | Long("help") => Ok(Command::Help),
        Short('V') | Long("version") => Ok(Command::Version),
        Long("autostart") => {
            let stay = match p.optional_value() {
                None => false,
                Some(v) if v == "stay" => true,
                Some(v) => {
                    return Err(
                        format!("unknown --autostart mode '{}' (try --autostart=stay)", v.to_string_lossy()).into()
                    );
                }
            };
            no_more(&mut p)?;
            Ok(Command::Menu { autostart: true, stay })
        }
        Value(v) => {
            let word = v.string()?;
            match word.as_str() {
                "new" | "n" => parse_new(&mut p),
                "attach" | "a" => {
                    let name = opt_value(&mut p)?;
                    no_more(&mut p)?;
                    Ok(Command::Attach(name))
                }
                "list" | "ls" => {
                    no_more(&mut p)?;
                    Ok(Command::List)
                }
                "rename" => {
                    let old = req_value(&mut p, "old name")?;
                    let new = req_value(&mut p, "new name")?;
                    no_more(&mut p)?;
                    Ok(Command::Rename { old, new })
                }
                "kill" | "rm" => {
                    let mut name = None;
                    let mut all = false;
                    while let Some(a) = p.next()? {
                        match a {
                            Long("all") | Short('a') => all = true,
                            Value(v) if name.is_none() => name = Some(v.string()?),
                            other => return Err(other.unexpected()),
                        }
                    }
                    if name.is_none() && !all {
                        return Err("missing session name (or use --all)".into());
                    }
                    Ok(Command::Kill { name, all })
                }
                "config" | "settings" => {
                    let sub = opt_value(&mut p)?;
                    no_more(&mut p)?;
                    match sub.as_deref() {
                        None => Ok(Command::Settings),
                        Some("path") => Ok(Command::ConfigPath),
                        Some("check") => Ok(Command::ConfigCheck),
                        Some("edit") => Ok(Command::ConfigEdit),
                        Some("default") => Ok(Command::ConfigDefault),
                        Some(other) => {
                            Err(format!("unknown config command '{other}' (try: path, check, edit, default)").into())
                        }
                    }
                }
                "shell-init" => {
                    let mut shell = None;
                    let mut opts = crate::shell::Autostart::default();
                    while let Some(arg) = p.next()? {
                        match arg {
                            Long("local") => opts.local = true,
                            Long("close") => opts.local_close = true,
                            Long("no-ssh") => opts.ssh = false,
                            Value(v) if shell.is_none() => shell = Some(v.string()?),
                            other => return Err(other.unexpected()),
                        }
                    }
                    if opts.local_close && !opts.local {
                        return Err("--close goes with --local".into());
                    }
                    if !opts.ssh && !opts.local {
                        return Err("with --no-ssh, add --local (or there's nothing to start)".into());
                    }
                    Ok(Command::ShellInit(shell.unwrap_or_else(crate::shell::detect), opts))
                }
                "help" => Ok(Command::Help),
                "version" => Ok(Command::Version),
                "__server" => parse_server(&mut p),
                name => {
                    no_more(&mut p)?;
                    Ok(Command::Open(name.to_string()))
                }
            }
        }
        other => Err(other.unexpected()),
    }
}

fn parse_new(p: &mut lexopt::Parser) -> Result<Command, lexopt::Error> {
    let mut name = None;
    let mut layout = None;
    let mut cwd = None;
    let mut detached = false;
    while let Some(a) = p.next()? {
        match a {
            Short('l') | Long("layout") => layout = Some(p.value()?.string()?),
            Short('c') | Long("cwd") => cwd = Some(PathBuf::from(p.value()?)),
            Short('d') | Long("detached") => detached = true,
            Value(v) if name.is_none() => name = Some(v.string()?),
            other => return Err(other.unexpected()),
        }
    }
    Ok(Command::New { name, layout, cwd, detached })
}

fn parse_server(p: &mut lexopt::Parser) -> Result<Command, lexopt::Error> {
    let mut args = ServerArgs {
        name: String::new(),
        layout: "single".into(),
        cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        cols: 80,
        rows: 24,
    };
    while let Some(a) = p.next()? {
        match a {
            Long("layout") => args.layout = p.value()?.string()?,
            Long("cwd") => args.cwd = PathBuf::from(p.value()?),
            Long("cols") => args.cols = p.value()?.parse()?,
            Long("rows") => args.rows = p.value()?.parse()?,
            Value(v) if args.name.is_empty() => args.name = v.string()?,
            other => return Err(other.unexpected()),
        }
    }
    if args.name.is_empty() {
        return Err("missing session name".into());
    }
    Ok(Command::Server(args))
}

fn opt_value(p: &mut lexopt::Parser) -> Result<Option<String>, lexopt::Error> {
    match p.next()? {
        None => Ok(None),
        Some(Value(v)) => Ok(Some(v.string()?)),
        Some(other) => Err(other.unexpected()),
    }
}

fn req_value(p: &mut lexopt::Parser, what: &str) -> Result<String, lexopt::Error> {
    match p.next()? {
        Some(Value(v)) => Ok(v.string()?),
        Some(other) => Err(other.unexpected()),
        None => Err(format!("missing {what}").into()),
    }
}

fn no_more(p: &mut lexopt::Parser) -> Result<(), lexopt::Error> {
    match p.next()? {
        None => Ok(()),
        Some(other) => Err(other.unexpected()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Command {
        parse_from(args.iter().copied()).unwrap()
    }

    #[test]
    fn bare_is_menu() {
        assert!(matches!(parse(&[]), Command::Menu { autostart: false, .. }));
        assert!(matches!(parse(&["--autostart"]), Command::Menu { autostart: true, stay: false }));
        assert!(matches!(parse(&["--autostart=stay"]), Command::Menu { autostart: true, stay: true }));
    }

    #[test]
    fn name_opens() {
        assert!(matches!(parse(&["work"]), Command::Open(n) if n == "work"));
    }

    #[test]
    fn new_with_options() {
        match parse(&["new", "dev", "-l", "vertical", "-d"]) {
            Command::New { name, layout, detached, .. } => {
                assert_eq!(name.as_deref(), Some("dev"));
                assert_eq!(layout.as_deref(), Some("vertical"));
                assert!(detached);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn kill_requires_target() {
        assert!(parse_from(["kill"]).is_err());
        assert!(matches!(parse(&["kill", "--all"]), Command::Kill { all: true, .. }));
    }

    #[test]
    fn ls_alias() {
        assert!(matches!(parse(&["ls"]), Command::List));
        assert!(matches!(parse(&["list"]), Command::List));
    }
}
