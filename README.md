# ✿ lazy

**Minimal. Lightweight. Intuitive. Kawaii.**

lazy is a small terminal multiplexer written in Rust. It keeps your shells
running when you disconnect, splits your terminal into tabs and panes, and
shows you which keys you can press, so you don't need a cheat sheet.

```
╭─ 1 zsh · ~/project ─────────────────────╮╭─ 2 vim · main.rs ────────────────────╮
│ ~/project ❯ cargo test                  ││ fn main() {                          │
│ test result: ok. 35 passed              ││     println!("hi ✿");                │
│                                         ││ }                                    │
╰─────────────────────────────────────────╯╰──────────────────────────────────────╯
 ✿  ❀ work   1 zsh   2 logs                              Ctrl+a menu  ⌂ dev  ◷ 12:34
```

- **A menu that guides you.** Run `lazy` to get a menu where you can create,
  attach, rename and end sessions with the arrow keys.
- **A layout picker.** Choose Single, Vertical, Horizontal or Main + Stack
  from small previews when you create a session.
- **Keys on screen.** Press `Ctrl+a` and a small popup lists every key you can
  press next. If you'd rather not use a prefix, switch to direct shortcuts
  (`Alt+t`, `Alt+←`, …).
- **Made for SSH.** Sessions live in a background server, so they survive
  detaching and dropped connections. You can opt in to showing the menu when
  you log in over SSH.
- **A pastel look by default.** Twelve themes: four soft single-color ones
  (sakura, lavender, sky, gray) and colorful ones (candy, rainbow, sunset,
  aurora, cafe, tokyo-night, tokyo-neon, cyber-city) that give each tab and
  pane its own color. Pick a symbol for the logo and the pane icons (flower,
  heart, star, sparkle, music, moon, diamond, shape); with `icons = "nerd"`
  they become Nerd Font icons. The status bar comes in three styles: simple,
  badges (a capsule per item), and deluxe (a filled bar of joined, colored
  segments). Colorful themes paint pane frames with a gradient.

> **Nerd Font icons** are drawn by the terminal on the machine you type on, so
> the font only needs to be installed there (for example on your Mac), not on
> the server. If you don't want to switch your main font, install *Symbols Nerd
> Font* and add it as a fallback or non-ASCII font in your terminal. Ghostty and
> WezTerm already include the symbols. Then set `ui.icons = "nerd"`.
- **One small static binary** (about 1.6 MB on Linux). It needs no runtime, no
  tmux and no Rust toolchain.

## Install

```sh
git clone https://github.com/lay-kuw/Lazy.git lazy
cd lazy
./install.sh
```

The installer:

1. detects your OS and CPU (Linux / macOS, x86_64 / ARM64)
2. downloads the matching prebuilt binary from GitHub Releases
3. checks its SHA-256 checksum
4. installs it to `~/.local/bin/lazy` without sudo

It only changes your shell config if you say yes, for example to add
`~/.local/bin` to your `PATH`. If no prebuilt binary exists yet but Rust is
installed, it builds lazy from the checkout instead.

| Option | Meaning |
|---|---|
| `--prefix DIR` | install somewhere else |
| `--version 0.1.0` / `--latest` | pick a release |
| `--from-source` | build with `cargo` instead (for development) |
| `--yes` | don't ask questions |

To uninstall, run `./uninstall.sh`. It removes the binary and asks before
removing your config or the autostart snippet.

## Use

```sh
lazy                 # open the startup menu
lazy work            # attach to "work", creating it if needed
lazy new dev -l main-stack -c ~/src/dev
lazy ls              # list sessions
lazy rename dev api
lazy kill api        # end a session (--all for every session)
lazy config          # settings screen (theme, icons, keys, layout, SSH)
lazy --help
```

### The startup menu

```
╭────────────────────────────────────────────────────────╮
│                     ✿  l a z y  ✿                      │
│       Minimal · Lightweight · Intuitive · Kawaii       │
│                                                        │
│     ✚  Create new session                          n   │
│   ▸ ⇢  Attach / manage sessions  (2)               a   │
│     ⚙  Settings                                    s   │
│     ⏻  Exit                                        q   │
│                                                        │
│  Sessions ──────────────────────────────────────────   │
│     ● work                attached  2026-11-30 09:12   │
│     ○ server              detached  2026-11-29 22:40   │
╰────────────────────────────────────────────────────────╯
  ↑↓ move   ⏎ select   n new   a attach   s settings   q quit
```

The bottom line always lists the keys that work on the current screen.
Destructive actions, such as ending a session, ask for confirmation first.

### Inside a session

Press the **prefix** (`Ctrl+a`) and a popup lists what you can do. Either
pick an entry with the arrow keys and press `Enter`, or press its key:

| Key | Action | Key | Action |
|---|---|---|---|
| `\|` | split → | `t` | new tab |
| `-` | split ↓ | `n` / `p` | next / previous tab |
| `x` | close pane | `1`–`9` | go to tab |
| `hjkl` | move focus | `,` | rename tab |
| `o` | move pane (choose with ←↓↑→, ⏎) | `Tab` | move tab (choose, ⏎) |
| `w` | close tab | | |
| `z` | zoom / restore | `[` | scroll & copy mode |
| `r` | resize mode | `s` | switch session |
| `d` | detach | `$` | rename session |
| `?` | all keys | `q` | end session |

`Ctrl+a Ctrl+a` sends a literal `Ctrl+a`.

With `keys.style = "direct"`, these work without a prefix: `Alt+n` (new pane),
`Alt+|` / `Alt+-` (split), `Alt+←↓↑→` (focus), `Alt+Shift+←↓↑→` (resize),
`Alt+o` (move pane), `Alt+g` (move tab), `Alt+z`, `Alt+t`, `Alt+,` / `Alt+.` (tabs), `Alt+1..9`, `Alt+u` (scroll),
`Alt+s`, `Alt+d`, and `Alt+?`.

> **macOS and the Option key.** Mac keyboards have no Alt key, so terminals
> send Option as Alt only after you turn that on:
>
> | Terminal | Setting |
> |---|---|
> | Terminal.app | Settings → Profiles → Keyboard → *Use Option as Meta key* |
> | iTerm2 | Settings → Profiles → Keys → *Left/Right Option key: Esc+* |
> | Ghostty | `macos-option-as-alt = true` |
> | kitty | `macos_option_as_alt yes` |
> | WezTerm | `send_composed_key_when_left_alt_is_pressed = false` |
> | Alacritty | `[window] option_as_alt = "Both"` |
>
> If you'd rather not change the terminal, keep `keys.style = "prefix"`, or
> pick your own keys in `lazy config` → **Shortcuts**: choose an action, press
> Enter, then press the new keys. (On a Mac without "Option as Meta" you can
> even use the characters Option types, like `†`.)

Prefer panes only? Set `general.tabs = false` (or **Tabs: off** in
`lazy config`). That hides the tab bar and the tab keys.

The status bar is set up in `lazy config` → **Status bar**: tick the items
you want and choose left, center or right for each. Besides session, tabs,
host and time, it can show the current directory, the git branch, the running
program, CPU load, memory, battery, the date, the ssh indicator, other people
attached, and your own text.

**Mouse:** click the logo or the hint in the status bar to open the menu
(click an entry to run it), click to focus a pane or tab, drag a border to
resize, drag to select and copy, double-click to select a word, and scroll the
wheel to go back through history. Hold Shift to select inside apps that use
the mouse.

> **Copying** sends the selection to your clipboard with the OSC 52 escape
> sequence, so it works over SSH, but only if your terminal supports OSC 52.
> Most do (iTerm2, kitty, WezTerm, Ghostty, Alacritty, Windows Terminal). In
> Terminal.app, or any terminal without it, hold the terminal's own
> select-modifier (often Option or Shift) and drag to use its native selection.

**Scroll / copy mode** (`Ctrl+a [`): `↑↓`/`jk`, `PgUp`/`PgDn`, `g`/`G`,
`v` to select, `V` to select lines, `y` to copy, `q` to leave.

## SSH autostart (opt-in)

When this is on, the lazy menu appears when you log in over SSH:

1. `ssh my-server` shows the lazy menu.
2. Create a new session (pick a layout) or attach to an existing one.
3. Work, then disconnect. The session keeps running.
4. Log in again and attach to the same session.

To turn it on, go to `lazy config` → **SSH autostart**. lazy adds a marked
snippet to your rc file after you confirm. You can also add it yourself:

```sh
lazy shell-init zsh >> ~/.zshrc     # or bash >> ~/.bashrc, fish >> ~/.config/fish/config.fish
```

The snippet only runs when the shell is interactive, `$SSH_TTY` is set, stdin
and stdout are terminals, and you aren't already inside lazy. Because of that,
`scp`, `sftp`, `rsync` and `ssh host command` are not affected. To skip it for
one login, choose **Continue without lazy** or set `LAZY_NO_AUTOSTART=1`. It
needs no change to the SSH server.

## Configuration

The config file lives at `~/.config/lazy/config.toml`, or under
`$XDG_CONFIG_HOME` if that is set. Every setting is optional. Without a file,
lazy uses the built-in defaults.

```sh
lazy config default   # print the fully documented default config
lazy config edit      # open it in $EDITOR (creates it the first time)
lazy config check     # validate, with friendly errors
```

```toml
[theme]
name = "sakura"            # sakura lavender sky gray | candy rainbow sunset aurora cafe tokyo-night tokyo-neon cyber-city
[theme.colors]
accent = "#f5a9c9"         # override any color

[ui]
icons = "unicode"          # nerd | unicode | ascii
border = "rounded"         # rounded | single | bold | double | ascii
pane_frames = true
symbol = "flower"          # flower | heart | star | sparkle | music | moon | diamond | shape

[status_bar]
style = "simple"           # simple | badges | deluxe
position = "bottom"
left = ["logo", "session", "tabs"]
right = ["mode", "hints", "host", "time"]
# all modules: logo, session, tabs, mode, hints, cwd, git, process, pane, user, host,
# ssh, clients, load, mem, battery, date, time, text, "text:anything"

[keys]
style = "prefix"           # prefix | direct
prefix = "Ctrl+a"
[keys.prefix_bindings]
"v" = "split-right"

# A layout of your own. "vertical" puts panes side by side.
[[layouts]]
name = "dev"
split = "vertical"
ratio = 0.6
panes = [ {}, { split = "horizontal", panes = [ { command = "git status" }, {} ] } ]
```

Errors point at the problem and suggest a fix:

```
lazy: there's a problem in ~/.config/lazy/config.toml ✿

  [theme] name = 'sakra' is not a theme (did you mean 'sakura'?) (available: sakura, lavender, sky, gray, candy, rainbow, sunset, aurora, cafe, tokyo-night, tokyo-neon, cyber-city)
```

## How it works

```
 lazy (client) ──Unix socket──▶ session server (one per session, setsid'd)
  raw terminal                    ├─ PTY + shell per pane
  input → events                  ├─ alacritty_terminal emulation per pane
  ANSI diff ◀──────────────────── └─ composes panes, bars and popups, sends diffs
```

- Each session's socket lives in `$XDG_RUNTIME_DIR/lazy/`, or in
  `/tmp/lazy-<uid>/` with mode `0700`. The server also checks that the peer's
  uid matches before it accepts a connection.
- Panes get `TERM=xterm-256color`, `LAZY=1` and `LAZY_SESSION=<name>`. Running
  `lazy` inside lazy refuses to nest.
- Logs are written to `~/.local/state/lazy/<session>.log`.

## Building

```sh
cargo build --release
cargo test
```

Release binaries are built by GitHub Actions when a `v*` tag is pushed. The
Linux builds are static (musl).

## License

MIT — see [LICENSE](LICENSE).
