<h1 align="center">✿ lazy ✿</h1>

<p align="center">
  A teeny-tiny, kawaii terminal multiplexer that keeps your shells cozy ₍ᐢ. .ᐢ₎♡<br>
  Minimal · Lightweight · Intuitive · Kawaii — one static binary, about 3 MB.
</p>

<p align="center">
  <a href="#-install"><img src="https://img.shields.io/badge/Linux-x86__64%20%7C%20ARM64-f5c2e7?logo=linux&logoColor=white" alt="Linux x86_64 | ARM64"></a>
  <a href="#-install"><img src="https://img.shields.io/badge/macOS-Intel%20%7C%20Apple%20Silicon-cba6f7?logo=apple&logoColor=white" alt="macOS Intel | Apple Silicon"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-stable-f38ba8?logo=rust&logoColor=white" alt="Rust stable"></a>
  <a href="#-how-it-works"><img src="https://img.shields.io/badge/runtime%20deps-none-b4befe" alt="No runtime dependencies"></a>
  <a href="#-install"><img src="https://img.shields.io/badge/size-~3MB-89dceb" alt="Size ~3MB"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-a6e3a1" alt="MIT License"></a>
</p>

<p align="center">｡･:*:･ﾟ★ your shells keep running while you're away ★ﾟ･:*:･｡</p>

<p align="center">
  <img src="assets/screenshot.png" width="820" alt="lazy with the candy theme: a main pane with git log, htop and a file list on the right, gradient pane frames and the deluxe status bar">
</p>

---

## 🌸 Contents

- [Features](#-features)
- [Install](#-install)
- [How to use](#-how-to-use)
- [Inside a session](#-inside-a-session)
- [Auto Start](#-auto-start)
- [Configuration](#-configuration)
- [How it works](#-how-it-works)
- [Development](#-development)
- [License](#-license)

## ✨ Features

- **🎀 A menu that guides you**: just type `lazy`. Create, attach, rename and end sessions with the arrow keys (or the mouse). The bottom line always shows the keys that work right now
- **🪄 Keys on screen**: press `Ctrl+a` and a little popup lists what you can do. Pick with the arrows and `Enter`, or press the key. Prefer no prefix? Switch to direct shortcuts like `Alt+t` and make your own
- **◫ Panes & tabs**: split side by side or stacked, pick from Single / Vertical / Horizontal / Main + Stack previews, resize by dragging borders, zoom, move between panes and tabs with a picker. Tabs can be turned off if you only want panes
- **🧳 Made for SSH**: sessions live in a background server, so they survive detaching and dropped connections. Opt in, and the menu greets you every time you log in — or every time you open a terminal on your own machine
- **🍬 Twelve themes**: soft single-color sakura, lavender, sky and gray, plus colorful candy, rainbow, sunset, aurora, cafe, tokyo-night, tokyo-neon and cyber-city, which paint every pane frame with a gradient
- **♡ Your own symbol**: flower ✿, heart ♥, star ★, sparkle ✦, music ♪, moon ☾, diamond ◆ or shape ● becomes the logo and the pane icons. With a Nerd Font they turn into cute icons
- **🌈 Three status bars**: simple, badges, or deluxe (a filled powerline bar). Tick the items you like: directory, git branch, running program, CPU, memory, battery, time and more
- **🔍 Scroll, search & copy**: scroll back with the wheel or `Ctrl+a [`, search with `Ctrl+/`, select with the mouse or `v`, copy with `y` (OSC 52, works over SSH)
- **🫧 Floating popups**: menus float over a softly dimmed screen with a little shadow, and inactive panes can fade a bit so you always know where you are
- **🇯🇵 Japanese friendly**: full-width characters, combining marks and emoji line up properly
- **⚡ Light**: one small static binary, no tmux, no runtime, no Rust needed to install

## 🎀 Install

```sh
git clone https://github.com/lay-kuw/Lazy.git lazy
cd lazy
./install.sh
```

The installer finds your OS and CPU, downloads the matching prebuilt binary, checks its SHA-256 checksum and puts it in `~/.local/bin/lazy`. No sudo needed ٩(ˊᗜˋ*)و
It only touches your shell config if you say yes (for example to add `~/.local/bin` to your `PATH`). If there's no prebuilt binary yet but Rust is installed, it builds from the checkout instead.

| Option | Meaning |
|---|---|
| `--prefix DIR` | install somewhere else |
| `--version 0.1.0` / `--latest` | pick a release |
| `--from-source` | build with `cargo` |
| `--yes` | don't ask questions |

To uninstall, run `./uninstall.sh`. It removes the binary and asks before removing your config, the logs or the autostart snippet.

## 🍓 How to use

<p align="center">
  <img src="assets/menu.png" width="560" alt="The lazy startup menu: Create, Attach, Settings and Exit, with the list of sessions below">
</p>

```sh
lazy                 # the startup menu
lazy work            # attach to "work", creating it if needed
lazy new dev -l main-stack -c ~/src/dev
lazy ls              # list sessions
lazy rename dev api
lazy kill api        # end a session (--all for every session)
lazy config          # settings: theme, symbol, status bar, shortcuts, Auto Start
lazy --help
```

Things that can't be undone, like ending a session, always ask first.

## 🧁 Inside a session

Press the **prefix** (`Ctrl+a`) and a popup shows what you can do:

| Key | Action | Key | Action |
|---|---|---|---|
| `d` | detach | `t` | new tab |
| `\|` / `-` | split → / ↓ | `Tab` | move tab (pick, ⏎) |
| `x` | close pane | `n` / `p` / `1`–`9` | next / previous / go to tab |
| `o` | move pane (pick, ⏎) | `,` / `w` | rename / close tab |
| `hjkl` | move focus | `s` | switch session |
| `z` | zoom / restore | `$` | rename session |
| `r` | resize mode | `q` | end session |
| `[` | scroll & copy mode | `?` | all keys |

`Ctrl+a Ctrl+a` sends a real `Ctrl+a`.

**Direct style** (`keys.style = "direct"`): no prefix at all — `Alt+n` new pane, `Alt+|` / `Alt+-` split, `Alt+←↓↑→` focus, `Alt+Shift+←↓↑→` resize, `Alt+o` move pane, `Alt+t` new tab, `Alt+1..9`, `Alt+u` scroll, `Alt+d` detach, `Alt+?` help. Change any of them in `lazy config` → **Shortcuts**: choose an action, press `Enter`, then press the new keys.

> **Note — Mac and the Option key**
> Terminals send Option as Alt only when you turn it on: Terminal.app *Use Option as Meta key*, iTerm2 *Option key: Esc+*, Ghostty `macos-option-as-alt = true`, kitty `macos_option_as_alt yes`, Alacritty `option_as_alt = "Both"`. Or just bind the characters Option types (like `†`) in **Shortcuts**.

**🐭 Mouse**: click a pane or tab to focus it, click the logo or hint to open the menu, drag borders to resize, drag to select and copy, double-click for a word, wheel to scroll back. Hold Shift to select inside apps that use the mouse themselves.

**🔍 Search**: press `Ctrl+/` anytime, or `/` after scrolling back with the wheel, and a search box pops up. Type, press `Enter`, then `n` / `N` jump between matches; `Esc` takes you back. Change or turn off the key with `keys.search`.

**📜 Scroll & copy mode** (`Ctrl+a [`): `↑↓` / `jk` move, `PgUp` / `PgDn`, `g` / `G` top / bottom, `/` search up, `?` search down (plain text; lowercase ignores case), `n` / `N` next / previous match, `v` select, `V` select lines, `y` copy, `q` leave.

> **Note — copying**
> Copies go to your clipboard with the OSC 52 escape sequence, so they work over SSH — as long as your terminal supports OSC 52 (iTerm2, kitty, WezTerm, Ghostty, Alacritty and Windows Terminal do).

**👯 Several terminals, one session**: everyone sees the same session; it takes the size of whoever typed last. A terminal with more room shows the spare space as soft dots.

## 🧳 Auto Start

Let the lazy menu show up by itself. Pick where in `lazy config` → **Auto Start**:

| Where | When | Leaving lazy |
|---|---|---|
| **SSH login** | you log in with `ssh my-server` | logs you out, so lazy always stays in front |
| **Local terminal** | you open a terminal window or tab on your own machine (a Mac, a Linux desktop) | back to the shell, or close the window — your choice |

Over SSH it looks like this:

1. `ssh my-server` shows the lazy menu
2. Create a session (pick a layout) or attach to one
3. Work, then disconnect — the session keeps running
4. Log in again and pick up where you left off

Press `!` in the menu for a plain shell instead.

lazy adds a small marked snippet to your rc file after you confirm, or add it yourself:

```sh
lazy shell-init zsh >> ~/.zshrc            # SSH logins (or bash >> ~/.bashrc, fish >> ~/.config/fish/config.fish)
lazy shell-init zsh --local >> ~/.zshrc    # SSH and local terminals (--close: leaving closes the window, --no-ssh: local only)
```

**Using bash?** Login shells (SSH, and every terminal on macOS) read `~/.bash_profile`, `~/.bash_login` or `~/.profile` instead of `~/.bashrc`. If yours doesn't load `~/.bashrc`, the Auto Start screen tells you; add this line to it:

```sh
[ -f ~/.bashrc ] && . ~/.bashrc
```

The snippet only runs in interactive shells with a terminal, never inside lazy itself, so `scp`, `sftp`, `rsync` and `ssh host command` are never affected. Terminals inside editors (VS Code and friends, JetBrains) and tmux are left alone. Skip it once with `LAZY_NO_AUTOSTART=1`. No SSH server changes needed.

## 🎨 Configuration

Everything is optional and lives in `~/.config/lazy/config.toml` (or under `$XDG_CONFIG_HOME`). Most of it can be changed in `lazy config`, with a live preview; saving keeps your own comments in the file.

```sh
lazy config default   # print the fully documented default config
lazy config edit      # open it in $EDITOR
lazy config check     # validate, with friendly errors
```

```toml
[theme]
name = "candy"        # sakura lavender sky gray | candy rainbow sunset aurora cafe tokyo-night tokyo-neon cyber-city
[theme.colors]
accent = "#ff8fc8"    # override any color

[ui]
icons = "nerd"        # nerd | unicode | ascii
symbol = "heart"      # flower heart star sparkle music moon diamond shape
border = "rounded"    # rounded | single | bold | double | ascii
pane_frames = true    # false: thin lines between panes instead of frames
dim_inactive = true   # fade the panes you're not in (on by default)

[general]
tabs = true           # false: panes only

[status_bar]
style = "deluxe"      # simple | badges | deluxe
left = ["logo", "session", "tabs"]
right = ["hints", "cwd", "git", "mem", "time"]
# also: mode, process, pane, user, host, ssh, clients, load, battery, date, text, "text:anything"

[keys]
style = "prefix"      # prefix | direct
prefix = "Ctrl+a"
search = "Ctrl+/"     # opens search anywhere; "none" leaves Ctrl+/ to your shell (undo)

# A layout of your own ("vertical" = side by side)
[[layouts]]
name = "dev"
split = "vertical"
ratio = 0.6
panes = [ {}, { split = "horizontal", panes = [ { command = "git status" }, {} ] } ]
```

Mistakes get a friendly hint:

```
lazy: there's a problem in ~/.config/lazy/config.toml ✿

  [theme] name = 'sakra' is not a theme (did you mean 'sakura'?)
```

> **Note — Nerd Font icons**
> Icons are drawn by the terminal you type in, so the font only needs to be on that machine (your Mac), not on the server. Installing *Symbols Nerd Font* as a fallback font is enough; Ghostty and WezTerm already include it.

## 🔧 How it works

```
 lazy (client) ──Unix socket──▶ session server (one per session)
  raw terminal                    ├─ a PTY + shell for every pane
  input → events                  ├─ alacritty_terminal emulation per pane
  screen diffs ◀───────────────── └─ composes panes, bars and popups
```

- Sockets live in `$XDG_RUNTIME_DIR/lazy/` or `/tmp/lazy-<uid>/` (mode `0700`), and the server checks the peer's uid. Session names are claimed with a lock so two starts can't collide
- Panes get `TERM=xterm-256color`, `LAZY=1` and `LAZY_SESSION=<name>`; lazy won't nest inside itself
- Logs: `~/.local/state/lazy/<session>.log`

## 🛠 Development

```sh
cargo build --release
cargo test             # unit tests + end-to-end tests with real PTYs
```

Release binaries are built by GitHub Actions when a `v*` tag is pushed. Linux builds are static (musl).

## 💌 License

MIT — see [LICENSE](LICENSE).
