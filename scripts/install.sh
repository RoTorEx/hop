#!/usr/bin/env sh
set -eu

repo="RoTorEx/hop"
ref="main"
install_dir="${HOP_INSTALL_DIR:-${HOME:-}/.hop}"
if [ -z "${HOP_INSTALL_DIR:-}" ] && [ ! -e "$install_dir" ] && [ -d "${HOME:-}/.toolbelt/hop" ]; then
    install_dir="${HOME:-}/.toolbelt/hop"
fi
update_profile=1
source_dir=""
release_archive=""

usage() {
    cat <<'USAGE'
Install hop from GitHub.

Usage:
  sh scripts/install.sh [--repo owner/name] [--ref ref] [--dir path] [--no-profile]
  sh scripts/install.sh --source path [--dir path] [--no-profile]
  sh scripts/install.sh --archive path [--dir path] [--no-profile]

Environment:
  HOP_REPO          GitHub repo, default RoTorEx/hop
  HOP_REF           branch, tag, or commit, default main
  HOP_INSTALL_DIR   install directory, default ~/.hop for a new installation
  GH_INSTALLER_TOKEN   GitHub token for private repo installs

The installer builds with Cargo, installs the binary under bin/, writes the
shell bridge, and adds one source line to the active bash/zsh profile.

Use --source to build from an existing local checkout or --archive to install
a matching GitHub release tarball without Cargo. An existing ~/.toolbelt/hop
home is reused when ~/.hop does not exist and no directory was specified.
USAGE
}

repo_override="${HOP_REPO:-}"
repo="${HOP_REPO:-$repo}"
ref="${HOP_REF:-$ref}"
installer_token="${GH_INSTALLER_TOKEN:-}"
case "$installer_token" in
    *[!A-Za-z0-9._-]*) echo "ERROR: invalid GH_INSTALLER_TOKEN." >&2; exit 1 ;;
esac

while [ "$#" -gt 0 ]; do
    case "$1" in
        --repo)
            if [ "$#" -lt 2 ]; then
                echo "ERROR: --repo requires a value." >&2
                exit 1
            fi
            repo="${2:-}"
            repo_override="$repo"
            shift 2
            ;;
        --repo=*)
            repo="${1#--repo=}"
            repo_override="$repo"
            shift
            ;;
        --ref)
            if [ "$#" -lt 2 ]; then
                echo "ERROR: --ref requires a value." >&2
                exit 1
            fi
            ref="${2:-}"
            shift 2
            ;;
        --ref=*)
            ref="${1#--ref=}"
            shift
            ;;
        --dir)
            if [ "$#" -lt 2 ]; then
                echo "ERROR: --dir requires a value." >&2
                exit 1
            fi
            install_dir="${2:-}"
            shift 2
            ;;
        --dir=*)
            install_dir="${1#--dir=}"
            shift
            ;;
        --source)
            if [ "$#" -lt 2 ]; then
                echo "ERROR: --source requires a value." >&2
                exit 1
            fi
            source_dir="${2:-}"
            shift 2
            ;;
        --source=*)
            source_dir="${1#--source=}"
            shift
            ;;
        --archive)
            if [ "$#" -lt 2 ] || [ -z "$2" ]; then
                echo "ERROR: --archive requires a file." >&2
                exit 1
            fi
            release_archive="$2"
            shift 2
            ;;
        --archive=*)
            release_archive="${1#--archive=}"
            if [ -z "$release_archive" ]; then
                echo "ERROR: --archive requires a file." >&2
                exit 1
            fi
            shift
            ;;
        --no-profile)
            update_profile=0
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "ERROR: unknown argument: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [ -z "${HOME:-}" ]; then
    echo "ERROR: HOME is not set." >&2
    exit 1
fi
if [ -z "$repo" ] || [ -z "$ref" ] || [ -z "$install_dir" ]; then
    echo "ERROR: repo, ref, and install directory must not be empty." >&2
    exit 1
fi
case "$repo" in
    */*/*|/*|*/|*[!A-Za-z0-9._/-]*|./*|../*|*/.|*/..) echo "ERROR: expected a GitHub owner/repository." >&2; exit 1 ;;
    */*) ;;
    *) echo "ERROR: expected a GitHub owner/repository." >&2; exit 1 ;;
esac
if [ -n "$source_dir" ] && [ -n "$release_archive" ]; then
    echo "ERROR: --source and --archive cannot be used together." >&2
    exit 1
fi
if [ -z "$release_archive" ] && ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: cargo is required. Install Rust from https://rustup.rs and run again." >&2
    exit 1
fi
if [ -z "$source_dir" ] && ! command -v tar >/dev/null 2>&1; then
    echo "ERROR: tar is required." >&2
    exit 1
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/hop-install.XXXXXX")"
archive="$tmp/source.tar.gz"
temporary_binary=""
temporary_init=""
temporary_token=""
temporary_marker=""
cleanup() {
    rm -rf "$tmp"
    for file in "$temporary_binary" "$temporary_init" "$temporary_token" "$temporary_marker"; do
        if [ -n "$file" ]; then rm -f -- "$file"; fi
    done
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

if [ -n "$release_archive" ]; then
    tar -xzf "$release_archive" -C "$tmp" hop
elif [ -n "$source_dir" ]; then
    if [ ! -f "$source_dir/Cargo.toml" ]; then
        echo "ERROR: local source does not contain Cargo.toml: $source_dir" >&2
        exit 1
    fi
else
    url="https://github.com/$repo/archive/$ref.tar.gz"
    echo "Downloading $url"
    if [ -n "$installer_token" ]; then
        if ! command -v curl >/dev/null 2>&1; then
            echo "ERROR: curl is required for authenticated installs." >&2
            exit 1
        fi
        printf 'header = "Authorization: Bearer %s"\n' "$installer_token" |
            curl -q -fsSL --proto '=https' --proto-redir '=https' --config - -o "$archive" -- "https://api.github.com/repos/$repo/tarball/$ref"
    elif command -v curl >/dev/null 2>&1; then
        curl -fsSL "$url" -o "$archive"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$archive" "$url"
    else
        echo "ERROR: curl or wget is required." >&2
        exit 1
    fi

    tar -xzf "$archive" -C "$tmp"
    source_dir="$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
    if [ -z "$source_dir" ]; then
        echo "ERROR: could not unpack source archive." >&2
        exit 1
    fi
fi

if [ -n "$release_archive" ]; then
    build_binary="$tmp/hop"
else
    echo "Building hop"
    source_dir="$(CDPATH='' cd -P -- "$source_dir" && pwd -P)"
    build_target_dir="${CARGO_TARGET_DIR:-$tmp/target}"
    case "$build_target_dir" in
        /*) ;;
        *) build_target_dir="$source_dir/$build_target_dir" ;;
    esac
    (cd "$source_dir" && CARGO_TARGET_DIR="$build_target_dir" cargo build --release --locked)
    build_binary="$build_target_dir/release/hop"
fi

mkdir -p "$install_dir"
install_dir="$(CDPATH='' cd -P -- "$install_dir" && pwd -P)"
bin_dir="$install_dir/bin"
installed_binary="$bin_dir/hop"
mkdir -p "$bin_dir"
temporary_binary="$(mktemp "$bin_dir/.hop-install.XXXXXX")"
temporary_init="$(mktemp "$install_dir/.init.XXXXXX")"
cp "$build_binary" "$temporary_binary"
chmod 0755 "$temporary_binary"
# Pinned older releases also support --shell-init, but predate the loader.
v6=1
if ! HOP_SHELL_BINARY="$installed_binary" "$temporary_binary" --shell-init --install-loader > "$temporary_init" 2>/dev/null; then
    v6=0
    HOP_SHELL_BINARY="$installed_binary" "$temporary_binary" --shell-init > "$temporary_init"
fi
test -s "$temporary_init"
chmod 0644 "$temporary_init"
for dest in "$installed_binary" "$install_dir/init.zsh"; do
    if [ -d "$dest" ]; then echo "ERROR: expected a file at $dest" >&2; exit 1; fi
done
if [ -n "$repo_override" ]; then
    temporary_marker="$(mktemp "$install_dir/.marker.XXXXXX")"
    printf 'repository = "%s"\n' "$repo" > "$temporary_marker"
    mv -f "$temporary_marker" "$install_dir/.hop-install"
else
    touch "$install_dir/.hop-install"
fi
mv -f "$temporary_init" "$install_dir/init.zsh"
mv -f "$temporary_binary" "$installed_binary"
if [ "$v6" -eq 1 ] && [ ! -e "$install_dir/config.toml" ] && [ ! -L "$install_dir/config.toml" ] && [ ! -d "$install_dir/routing" ]; then
    if "$installed_binary" help init >/dev/null 2>&1; then
        HOP_HOME="$install_dir" "$installed_binary" init
    else
        (set -C; umask 077; printf 'version = 6\n' > "$install_dir/config.toml") || test -f "$install_dir/config.toml"
    fi
fi
if [ -n "$installer_token" ]; then
    temporary_token="$(mktemp "$install_dir/.gh-token.XXXXXX")"
    printf '%s\n' "$installer_token" > "$temporary_token"
    chmod 0600 "$temporary_token"
    mv -f "$temporary_token" "$install_dir/gh-token"
fi

profile_source() {
    case "$install_dir/" in
        "$HOME/"*) prefix="\$HOME/"; relative=${install_dir#"$HOME"/} ;;
        *) prefix=''; relative="$install_dir" ;;
    esac
    escaped="$(printf '%s' "$relative/init.zsh" | sed 's/[\\"$`]/\\&/g')"
    printf 'source "%s%s"\n' "$prefix" "$escaped"
}

update_one_profile() {
    profile_file="$1"
    mkdir -p "$(dirname "$profile_file")"
    touch "$profile_file"
    line="$(profile_source)"
    if ! sed 's/^[[:space:]]*//' "$profile_file" | grep -Fqx -- "$line"; then
        printf '\n%s\n' "$line" >> "$profile_file"
    fi
    echo "Updated $profile_file"
}

if [ "$update_profile" -eq 1 ]; then
    profile=""
    case "${SHELL:-}" in
        */zsh) profile="$HOME/.zshrc" ;;
        */bash) profile="$HOME/.bashrc" ;;
        *)
            echo "Shell integration supports bash and zsh; profile was not changed." >&2
            ;;
    esac

    if [ -n "$profile" ]; then
        update_one_profile "$profile"
    fi
fi

echo "Installed $installed_binary"
echo "Open a new shell or activate this one with:"
profile_source
