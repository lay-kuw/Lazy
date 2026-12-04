#!/bin/sh
# lazy installer — downloads a prebuilt binary, verifies its checksum and
# installs it into ~/.local/bin (no sudo needed).
#
#   ./install.sh                  install the version of this checkout
#   ./install.sh --latest         install the newest release
#   ./install.sh --version 0.1.0  install a specific release
#   ./install.sh --prefix DIR     install into DIR instead of ~/.local/bin
#   ./install.sh --from-source    build with cargo instead of downloading
#   ./install.sh --yes            don't ask questions
#
# Nothing outside the install directory is changed unless you say yes.

set -eu

REPO="lay-kuw/Lazy"
BIN="lazy"
PREFIX="${LAZY_INSTALL_DIR:-$HOME/.local/bin}"
VERSION=""
FROM_SOURCE=0
ASSUME_YES=0

pink() { printf '\033[38;5;218m%s\033[0m\n' "$*"; }
info() { printf '  \033[38;5;183m✿\033[0m %s\n' "$*"; }
warn() { printf '  \033[38;5;216m!\033[0m %s\n' "$*" >&2; }
die() { printf '  \033[38;5;210m✗\033[0m %s\n' "$*" >&2; exit 1; }

ask() {
    # ask "question" → 0 for yes. Defaults to no; --yes answers yes.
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
    --version) VERSION="${2#v}"; shift 2 ;;
    --version=*) VERSION="${1#*=}"; VERSION="${VERSION#v}"; shift ;;
    --latest) VERSION="latest"; shift ;;
    --from-source) FROM_SOURCE=1; shift ;;
    -y | --yes) ASSUME_YES=1; shift ;;
    -h | --help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
    esac
done

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)

pink ""
pink "  ✿  l a z y  ✿   installer"
pink ""

# ─── platform ────────────────────────────────────────────────────────────
os=$(uname -s)
arch=$(uname -m)
case "$os" in
Linux) os_part="unknown-linux-musl" ;;
Darwin) os_part="apple-darwin" ;;
*) die "unsupported OS: $os (lazy runs on Linux and macOS)" ;;
esac
case "$arch" in
x86_64 | amd64) arch_part="x86_64" ;;
aarch64 | arm64) arch_part="aarch64" ;;
*) die "unsupported CPU: $arch (lazy supports x86_64 and ARM64)" ;;
esac
TARGET="${arch_part}-${os_part}"
info "platform: $os $arch → $TARGET"

# ─── version ─────────────────────────────────────────────────────────────
if [ -z "$VERSION" ] && [ -f "$SCRIPT_DIR/Cargo.toml" ]; then
    VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$SCRIPT_DIR/Cargo.toml" | head -n 1)
fi
[ -n "$VERSION" ] || VERSION="latest"

fetch() {
    # fetch URL FILE
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        return 2
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | sed 's/.*= //'
    else
        return 1
    fi
}

TMP=$(mktemp -d 2>/dev/null || mktemp -d -t lazy)
trap 'rm -rf "$TMP"' EXIT INT TERM

find_cargo() {
    if command -v cargo >/dev/null 2>&1; then
        command -v cargo
    elif [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
        echo "${CARGO_HOME:-$HOME/.cargo}/bin/cargo"
    else
        return 1
    fi
}

build_from_source() {
    CARGO=$(find_cargo) || die "cargo not found — install a prebuilt release instead (no Rust needed)"
    [ -f "$SCRIPT_DIR/Cargo.toml" ] || die "--from-source must be run from a lazy checkout"
    info "building from source with cargo (this takes a minute)…"
    (cd "$SCRIPT_DIR" && "$CARGO" build --release --locked) || die "build failed"
    cp "$SCRIPT_DIR/target/release/$BIN" "$TMP/$BIN"
}

download() {
    if [ "$VERSION" = "latest" ]; then
        base="https://github.com/$REPO/releases/latest/download"
    else
        base="https://github.com/$REPO/releases/download/v$VERSION"
    fi
    asset="lazy-$TARGET.tar.gz"
    info "downloading $asset ($VERSION)…"
    fetch "$base/$asset" "$TMP/$asset" 2>/dev/null || return 1
    fetch "$base/SHA256SUMS" "$TMP/SHA256SUMS" || die "could not download SHA256SUMS; refusing to install an unverified binary"

    expected=$(grep " \*\{0,1\}$asset\$" "$TMP/SHA256SUMS" | cut -d' ' -f1 | head -n 1)
    [ -n "$expected" ] || die "no checksum for $asset in SHA256SUMS"
    actual=$(sha256 "$TMP/$asset") || die "no sha256 tool found (need sha256sum, shasum or openssl)"
    [ "$expected" = "$actual" ] || die "checksum mismatch for $asset — download corrupted or tampered with"
    info "checksum ok ($actual)"
    tar -xzf "$TMP/$asset" -C "$TMP" || die "could not unpack $asset"
    [ -f "$TMP/$BIN" ] || die "archive did not contain '$BIN'"
}

if [ "$FROM_SOURCE" = 1 ]; then
    build_from_source
elif ! download; then
    warn "no prebuilt binary found for $TARGET ($VERSION)"
    if find_cargo >/dev/null && [ -f "$SCRIPT_DIR/Cargo.toml" ]; then
        info "Rust is available, so building it from this checkout instead"
        build_from_source
    else
        die "nothing to install yet. Check https://github.com/$REPO/releases (building from source needs Rust: https://rustup.rs)"
    fi
fi

# ─── install ─────────────────────────────────────────────────────────────
mkdir -p "$PREFIX" || die "cannot create $PREFIX"
# Absolute, since it may end up in an rc file.
PREFIX=$(CDPATH='' cd -- "$PREFIX" && pwd) || die "cannot open $PREFIX"
[ -w "$PREFIX" ] || die "$PREFIX is not writable (pick another with --prefix)"
chmod 755 "$TMP/$BIN"
mv -f "$TMP/$BIN" "$PREFIX/$BIN"
info "installed $PREFIX/$BIN"
"$PREFIX/$BIN" --version >/dev/null 2>&1 || warn "the installed binary did not run; please report this"

# ─── PATH ────────────────────────────────────────────────────────────────
case ":$PATH:" in
*":$PREFIX:"*) on_path=1 ;;
*) on_path=0 ;;
esac

if [ "$on_path" = 0 ]; then
    # Quoted for the rc file, so spaces and the like survive.
    sh_line="export PATH=\"$(printf '%s' "$PREFIX" | sed 's/[\\"$`]/\\&/g'):\$PATH\""
    case "$PREFIX" in
    *[!A-Za-z0-9_./-]*) fish_line="fish_add_path '$(printf '%s' "$PREFIX" | sed "s/[\\\\']/\\\\&/g")'" ;;
    *) fish_line="fish_add_path $PREFIX" ;;
    esac
    shell_name=$(basename "${SHELL:-sh}")
    case "$shell_name" in
    zsh) rc="${ZDOTDIR:-$HOME}/.zshrc"; line=$sh_line ;;
    bash) rc="$HOME/.bashrc"; line=$sh_line ;;
    fish) rc="${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; line=$fish_line ;;
    *) rc="$HOME/.profile"; line=$sh_line ;;
    esac
    if [ -f "$rc" ] && grep -qxF "$line" "$rc"; then
        # Already in the rc file, just not in this shell (e.g. ssh host cmd).
        info "$rc already adds $PREFIX to your PATH — open a new shell to use lazy"
    else
        warn "$PREFIX is not on your PATH yet"
        if ask "add it to $rc?"; then
            mkdir -p "$(dirname "$rc")"
            printf '\n# added by the lazy installer\n%s\n' "$line" >>"$rc"
            info "added to $rc — open a new shell (or run: $line)"
        else
            info "add this line to $rc yourself:"
            printf '      %s\n' "$line"
        fi
    fi
fi

pink ""
pink "  all done! ✿"
echo "    start:            lazy"
echo "    settings:         lazy config"
echo "    Auto Start:       lazy config → Auto Start (optional, opt-in)"
echo "    uninstall:        ./uninstall.sh"
echo ""
