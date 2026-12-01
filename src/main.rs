//! lazy — Minimal. Lightweight. Intuitive. Kawaii.

mod bar;
mod cli;
mod client;
mod config;
mod ipc;
mod keys;
mod layout;
mod paths;
mod render;
mod server;
mod session;
mod shell;
mod sys;
mod theme;
mod tui;

use std::process::ExitCode;

use cli::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `lazy --autostart` exit code for "continue in a plain shell"; anything
/// non-zero keeps the shell, 0 logs out.
const SHELL_EXIT: u8 = 3;

fn main() -> ExitCode {
    let cmd = match cli::parse() {
        Ok(cmd) => cmd,
        Err(e) => {
            eprintln!("lazy: {e}");
            eprintln!("Try 'lazy --help' for more information.");
            return ExitCode::from(2);
        }
    };

    match run(cmd) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("lazy: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: Command) -> Result<ExitCode, String> {
    // The hidden server entry point must not load or validate anything that
    // could print to a terminal it no longer owns.
    if let Command::Server(args) = cmd {
        server::run(args);
        return Ok(ExitCode::SUCCESS);
    }

    match cmd {
        Command::Help => {
            print!("{}", cli::HELP);
            Ok(ExitCode::SUCCESS)
        }
        Command::Version => {
            println!("lazy {VERSION}");
            Ok(ExitCode::SUCCESS)
        }
        Command::ShellInit(shell, opts) => {
            print!("{}", shell::snippet(&shell, opts)?);
            Ok(ExitCode::SUCCESS)
        }
        Command::List => {
            session::print_list()?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Kill { name, all } => {
            session::kill_cmd(name.as_deref(), all)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Rename { old, new } => {
            session::rename(&old, &new)?;
            println!("✿ renamed '{old}' → '{new}'");
            Ok(ExitCode::SUCCESS)
        }
        Command::ConfigPath => {
            println!("{}", paths::config_file().display());
            Ok(ExitCode::SUCCESS)
        }
        Command::ConfigCheck => {
            let path = paths::config_file();
            if !path.exists() {
                println!("✿ no config file at {} (defaults are used)", path.display());
                return Ok(ExitCode::SUCCESS);
            }
            config::Config::load()?;
            println!("✿ {} looks good!", path.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::ConfigEdit => {
            config::edit()?;
            Ok(ExitCode::SUCCESS)
        }
        Command::ConfigDefault => {
            print!("{}", config::DEFAULT_CONFIG);
            Ok(ExitCode::SUCCESS)
        }
        Command::Settings => {
            guard_tty()?;
            let cfg = config::Config::load()?;
            tui::run_settings(cfg)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Menu { autostart, stay } => {
            if autostart && (std::env::var_os("LAZY").is_some() || !sys::is_tty()) {
                // Never nest, never disturb non-interactive logins — and never
                // return 0 here, which the shell snippet reads as "log out".
                return Ok(ExitCode::from(SHELL_EXIT));
            }
            guard_nested()?;
            guard_tty()?;
            // With autostart lazy stays in front: detaching or ending a session
            // comes back to the menu. Exit code 0 means "log out" to the shell
            // snippet; SHELL_EXIT means "stay in a plain shell".
            let mut note = None;
            let mut exit_next = false;
            loop {
                let cfg = config::Config::load()?;
                // The menu says "log out" / "close" only when leaving really does.
                match tui::run_menu(cfg, autostart && !stay, note.take(), exit_next)? {
                    tui::MenuResult::Attach(name) => {
                        let end = client::attach(&name)?;
                        if !autostart {
                            println!("{}", end.message);
                            return Ok(ExitCode::SUCCESS);
                        }
                        // Left with `exit`? Then logging out is the likely next step.
                        exit_next = end.session_over;
                        note = Some(end.message.trim_start_matches("✿ ").to_string());
                    }
                    tui::MenuResult::Exit => return Ok(ExitCode::SUCCESS),
                    tui::MenuResult::Shell => return Ok(ExitCode::from(SHELL_EXIT)),
                }
            }
        }
        Command::Open(name) => {
            session::validate_name(&name)?;
            guard_nested()?;
            guard_tty()?;
            if !session::exists(&name) {
                let cfg = config::Config::load()?;
                session::create(&name, &cfg.general.default_layout, None)?;
            }
            client::attach_loop(&name)
        }
        Command::New { name, layout, cwd, detached } => {
            if let Some(n) = &name {
                session::validate_name(n)?;
            }
            if !detached {
                guard_nested()?;
                guard_tty()?;
            }
            let cfg = config::Config::load()?;
            let name = match name {
                Some(n) => n,
                None => session::auto_name(),
            };
            session::validate_name(&name)?;
            if session::exists(&name) {
                return Err(format!("session '{name}' already exists (attach with 'lazy {name}')"));
            }
            let layout = layout.unwrap_or_else(|| cfg.general.default_layout.clone());
            if cfg.find_layout(&layout).is_none() {
                return Err(format!("unknown layout '{layout}' (available: {})", cfg.layout_names().join(", ")));
            }
            session::create(&name, &layout, cwd.as_deref())?;
            if detached {
                println!("✿ created session '{name}'");
                return Ok(ExitCode::SUCCESS);
            }
            client::attach_loop(&name)
        }
        Command::Attach(name) => {
            guard_nested()?;
            guard_tty()?;
            let name = match name {
                Some(n) => n,
                None => session::most_recent().ok_or("no sessions yet — start one with 'lazy new'")?,
            };
            if !session::exists(&name) {
                return Err(format!("no session named '{name}' (see 'lazy ls')"));
            }
            client::attach_loop(&name)
        }
        Command::Server(_) => unreachable!(),
    }
}

fn guard_tty() -> Result<(), String> {
    if !sys::is_tty() {
        return Err("this needs an interactive terminal".into());
    }
    Ok(())
}

fn guard_nested() -> Result<(), String> {
    if let Ok(s) = std::env::var("LAZY_SESSION") {
        if std::env::var_os("LAZY_FORCE_NESTED").is_none() {
            return Err(format!(
                "you are already inside lazy session '{s}' ✿\n      \
                 switch sessions with the session picker instead (prefix + s),\n      \
                 or set LAZY_FORCE_NESTED=1 if you really want to nest."
            ));
        }
    }
    Ok(())
}
