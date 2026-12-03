#!/usr/bin/env bash

set -euo pipefail

mode="${CGM_INSTALL_MODE:-}"
mirror="${CGM_MIRROR:-}"

die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

install_completion=true
case $# in
    0) ;;
    1)
        case "$1" in
            --no-completion) install_completion=false ;;
            *) die "Unknown argument: $1" ;;
        esac
        ;;
    *) die "Usage: install.sh [--no-completion]" ;;
esac

case "$mode" in
    user) ;;
    system)
        [[ "$EUID" -eq 0 ]] || die "System installation requires root; run the script with sudo or select CGM_INSTALL_MODE=user"
        ;;
    *) die "CGM_INSTALL_MODE must be user or system" ;;
esac

case "$mirror" in
    github|gitee) ;;
    *) die "CGM_MIRROR must be github or gitee" ;;
esac

BINARY_NAME="cgm"
GITEE_REPOSITORY="ying_luan/cgm"
GITHUB_REPOSITORY="Ying-Luan/cgm"
TARGET="x86_64-unknown-linux-gnu"

case "$mode" in
    user) INSTALL_DIR="${HOME:?HOME must be set}/.local/bin" ;;
    system) INSTALL_DIR="/usr/local/bin" ;;
esac

download() {
    local url="$1"
    local output="$2"

    curl \
        --fail \
        --location \
        --proto '=https' \
        --show-error \
        --silent \
        --tlsv1.2 \
        --output "$output" \
        "$url"
}

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "Required command not found: $1"
}

for command_name in curl install mkdir mktemp rm sha256sum tar uname xz; do
    require_command "$command_name"
done

[[ "$(uname -s)" == "Linux" ]] || die "Only Linux is supported"
[[ "$(uname -m)" == "x86_64" ]] || die "Unsupported architecture: $(uname -m)"

archive_name="$BINARY_NAME-$TARGET.tar.xz"
checksum_name="$archive_name.sha256"

temp_dir="$(mktemp -d)"
trap 'rm -rf "$temp_dir"' EXIT

case "$mirror" in
    gitee)
        release_metadata="$(download "https://gitee.com/api/v5/repos/$GITEE_REPOSITORY/releases/latest" /dev/stdout)" \
            || die "Failed to query latest Gitee release"
        if [[ "$release_metadata" =~ \"tag_name\":\"([^\"]+)\" ]]; then
            release_tag="${BASH_REMATCH[1]}"
        else
            die "Failed to resolve latest Gitee release"
        fi
        release_url="https://gitee.com/$GITEE_REPOSITORY/releases/download/$release_tag"
        ;;
    github)
        release_url="https://github.com/$GITHUB_REPOSITORY/releases/latest/download"
        ;;
esac

# Download the release archive and checksum
printf 'Downloading %s from %s...\n' "$archive_name" "$mirror"
download "$release_url/$archive_name" "$temp_dir/$archive_name" \
    || die "Failed to download release archive"
download "$release_url/$checksum_name" "$temp_dir/$checksum_name" \
    || die "Failed to download release checksum"

# Verify checksum
read -r expected_checksum _ <"$temp_dir/$checksum_name"
[[ "$expected_checksum" =~ ^[0-9a-fA-F]{64}$ ]] || die "Invalid checksum file"
actual_checksum_line="$(sha256sum "$temp_dir/$archive_name")"
actual_checksum="${actual_checksum_line%% *}"
[[ "$actual_checksum" == "$expected_checksum" ]] || die "Checksum verification failed"

# Extract the archive
mkdir "$temp_dir/extracted"
tar -xJf "$temp_dir/$archive_name" -C "$temp_dir/extracted"
archive_dir="${archive_name%.tar.xz}"
source_binary="$temp_dir/extracted/$archive_dir/$BINARY_NAME"
[[ -f "$source_binary" ]] || die "Release archive does not contain $BINARY_NAME"

if "$source_binary" status --quiet; then
    die "cgm is already running. Stop the daemon as its owner before installing"
else
    status=$?
    [[ "$status" -eq 1 ]] || die "Cannot verify daemon status (status --quiet returned $status); refusing installation"
fi

# Install the binary
install_path="$INSTALL_DIR/$BINARY_NAME"
install -D -m 0755 "$source_binary" "$install_path"

printf 'Installed %s to %s\n' "$("$install_path" --version)" "$install_path"

# check if the install directory is in PATH
case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        printf 'Warning: %s is not in PATH. Add it for this session:\n' "$INSTALL_DIR" >&2
        printf '  export PATH=%q:$PATH\n' "$INSTALL_DIR" >&2
        printf 'For future sessions, add it to your shell configuration.\n' >&2
        ;;
esac

# Install Bash completion if requested
if [[ "$install_completion" == true ]]; then
    if ! "$install_path" completion bash --install "$mode"; then
        printf 'Warning: Failed to install Bash completion.\n' >&2
    fi
fi
