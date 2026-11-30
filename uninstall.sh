#!/bin/sh
# lazy uninstaller. Removes the binary; asks before touching anything else.
#
#   ./uninstall.sh                remove ~/.local/bin/lazy (asks about the rest)
#   ./uninstall.sh --prefix DIR   the directory lazy was installed into
#   ./uninstall.sh --yes          answer yes to every question (removes config too)

set -eu

PREFIX="${LAZY_INSTALL_DIR:-$HOME/.local/bin}"
ASSUME_YES=0
BEGIN="# >>> lazy autostart >>>"
END="# <<< lazy autostart <<<"

info() { printf '  \033[38;5;183m✿\033[0m %s\n' "$*"; }
warn() { printf '  \033[38;5;216m!\033[0m %s\n' "$*" >&2; }

ask() {
    [ "$ASSUME_YES" = 1 ] && return 0
    [ -t 0 ] || return 1
    printf '  ? %s [y/N] ' "$1"
    read -r answer || return 1
    case "$answer" in y | Y | yes | YES) return 0 ;; *) return 1 ;; esac
}

while [ $# -gt 0 ]; do
    case "$1" in
    --prefix) PREFIX="$2"; shift 2 ;;
    --prefix=*) PREFIX="${1#*=}"; shift ;;
    -y | --yes) ASSUME_YES=1; shift ;;
    -h | --help) sed -n '2,6p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) warn "unknown option: $1"; exit 2 ;;
    esac
done

BIN="$PREFIX/lazy"

# Running sessions keep programs alive; offer to end them first.
if [ -x "$BIN" ]; then
    if "$BIN" ls 2>/dev/null | grep -qE 'attached|detached'; then
        "$BIN" ls
        if ask "end these sessions now?"; then
            "$BIN" kill --all || true
        fi
    fi
fi

if [ -e "$BIN" ]; then
    rm -f "$BIN"
    info "removed $BIN"
else
    warn "no lazy binary at $BIN (use --prefix if you installed elsewhere)"
fi

# Autostart snippets, only between our markers.
for rc in "${ZDOTDIR:-$HOME}/.zshrc" "$HOME/.bashrc" "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; do
    [ -f "$rc" ] || continue
    if grep -qF "$BEGIN" "$rc"; then
        if ask "remove the lazy autostart snippet from $rc?"; then
            tmp="$rc.lazy-tmp"
            awk -v b="$BEGIN" -v e="$END" '$0 == b { skip = 1; next } skip && $0 == e { skip = 0; next } !skip' "$rc" >"$tmp" && cat "$tmp" >"$rc" && rm -f "$tmp"
            info "cleaned $rc"
        fi
    fi
done

CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/lazy"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/lazy"
if [ -d "$CONFIG_DIR" ] && ask "delete your config in $CONFIG_DIR?"; then
    rm -rf "$CONFIG_DIR"
    info "removed $CONFIG_DIR"
fi
if [ -d "$STATE_DIR" ]; then
    rm -rf "$STATE_DIR"
    info "removed logs in $STATE_DIR"
fi

info "bye bye ✿"
