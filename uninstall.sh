#!/bin/sh
# lazy uninstaller. Removes the binary; asks before touching anything else.
#
#   ./uninstall.sh                remove ~/.local/bin/lazy (asks about the rest)
#   ./uninstall.sh --prefix DIR   the directory lazy was installed into
#   ./uninstall.sh --yes          answer yes to every question (removes config and logs too)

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

sessions_running() {
    [ -x "$BIN" ] && "$BIN" ls 2>/dev/null | grep -E 'attached|detached' >/dev/null
}

# Running sessions keep programs alive; offer to end them first.
KEPT_SESSIONS=0
if sessions_running; then
    "$BIN" ls
    if ask "end these sessions now?"; then
        "$BIN" kill --all || true
    fi
    if sessions_running; then
        KEPT_SESSIONS=1
    fi
fi

if [ -e "$BIN" ]; then
    rm -f "$BIN"
    info "removed $BIN"
else
    warn "no lazy binary at $BIN (use --prefix if you installed elsewhere)"
fi

# Print FILE without our snippet. Fails when the markers don't pair up:
# guessing where the snippet ends could take your own lines with it.
without_snippet() {
    LC_ALL=C awk -v b="$BEGIN" -v e="$END" '
        { l = $0; sub(/[ \t\r]+$/, "", l) }
        l == b { if (skip) { bad = 1; exit }; skip = 1; next }
        l == e { if (!skip) { bad = 1; exit }; skip = 0; next }
        !skip
        END { exit (bad || skip) }
    ' "$1"
}

# Replace the rc file in one step, keeping its permissions. A symlink (into
# a dotfiles directory, say) stays one.
clean_rc() {
    file=$1
    while [ -L "$file" ]; do
        link=$(readlink "$file") || return 1
        case "$link" in /*) file=$link ;; *) file=$(dirname "$file")/$link ;; esac
    done
    tmp=$(mktemp "$file.lazy-XXXXXX") || return 1
    if cp -p "$file" "$tmp" && without_snippet "$file" >"$tmp" && mv -f "$tmp" "$file"; then
        return 0
    fi
    rm -f "$tmp"
    return 1
}

for rc in "${ZDOTDIR:-$HOME}/.zshrc" "$HOME/.bashrc" "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; do
    [ -f "$rc" ] || continue
    if LC_ALL=C grep -qF "$BEGIN" "$rc"; then
        if ! without_snippet "$rc" >/dev/null; then
            warn "the lazy autostart markers in $rc don't pair up; left it alone, please remove the snippet by hand"
        elif ask "remove the lazy autostart snippet from $rc?"; then
            if clean_rc "$rc"; then
                info "cleaned $rc"
            else
                warn "could not change $rc; left it as it was"
            fi
        fi
    fi
done

CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/lazy"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/lazy"
if [ -d "$CONFIG_DIR" ] && ask "delete your config in $CONFIG_DIR?"; then
    rm -rf "$CONFIG_DIR"
    info "removed $CONFIG_DIR"
fi
if [ -d "$STATE_DIR" ] && [ "$KEPT_SESSIONS" = 1 ]; then
    info "kept the logs in $STATE_DIR (sessions are still running)"
elif [ -d "$STATE_DIR" ] && ask "delete the logs in $STATE_DIR?"; then
    rm -rf "$STATE_DIR"
    info "removed logs in $STATE_DIR"
fi

info "bye bye ✿"
