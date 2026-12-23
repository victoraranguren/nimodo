#!/usr/bin/env sh
# nimodo installer — installs the prebuilt Linux x86_64 binary (no Rust required)
# or falls back cleanly to `cargo install` on other platforms.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/victoraranguren/nimodo/main/install.sh | sh
#
# Optional environment variables:
#   NIMODO_VERSION      Install a specific tag (e.g. "v0.6.0"). Defaults to latest release.
#   NIMODO_INSTALL_DIR  Destination directory (defaults to "$HOME/.local/bin", or "/usr/local/bin" as root).

set -eu

REPO="victoraranguren/nimodo"
BIN_NAME="nimodo"

info() {
  printf "\033[1;34m[nimodo]\033[0m %s\n" "$1"
}

ok() {
  printf "\033[1;32m[nimodo]\033[0m %s\n" "$1"
}

warn() {
  printf "\033[1;33m[nimodo]\033[0m %s\n" "$1" >&2
}

err() {
  printf "\033[1;31m[nimodo]\033[0m %s\n" "$1" >&2
  exit 1
}

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    err "Required command '$1' is not installed."
  fi
}

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
    Linux)
      case "$arch" in
        x86_64|amd64) echo "x86_64-unknown-linux-gnu" ;;
        *) echo "" ;;
      esac
      ;;
    *)
      echo ""
      ;;
  esac
}

resolve_latest_tag() {
  if [ -n "${NIMODO_VERSION:-}" ]; then
    echo "$NIMODO_VERSION"
    return
  fi
  tag="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
    | head -n 1)"
  if [ -z "$tag" ]; then
    echo "v0.6.0"
  else
    echo "$tag"
  fi
}

verify_checksum() {
  sums_file="$1"
  archive_name="$2"
  archive_dir="$3"

  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$archive_dir" && grep " ${archive_name}\$" "$sums_file" | sha256sum -c - >/dev/null 2>&1) \
      || err "SHA-256 checksum verification failed for ${archive_name}."
    ok "SHA-256 checksum verified."
  elif command -v shasum >/dev/null 2>&1; then
    (cd "$archive_dir" && grep " ${archive_name}\$" "$sums_file" | shasum -a 256 -c - >/dev/null 2>&1) \
      || err "SHA-256 checksum verification failed for ${archive_name}."
    ok "SHA-256 checksum verified."
  else
    warn "sha256sum/shasum not found; skipping checksum verification."
  fi
}

main() {
  need_cmd curl
  need_cmd tar

  target="$(detect_target)"

  if [ -z "$target" ]; then
    warn "No prebuilt binary for $(uname -s) $(uname -m) yet."
    if command -v cargo >/dev/null 2>&1; then
      info "Building from source with Cargo..."
      cargo install --git "https://github.com/${REPO}" --force
      ok "Installed ${BIN_NAME} via Cargo. Run 'nimodo .' to start."
      exit 0
    fi
    err "Install Rust (https://rustup.rs) and run: cargo install --git https://github.com/${REPO}"
  fi

  tag="$(resolve_latest_tag)"
  archive_stem="${BIN_NAME}-${tag}-${target}"
  archive_name="${archive_stem}.tar.gz"
  base_url="https://github.com/${REPO}/releases/download/${tag}"

  if [ -n "${NIMODO_INSTALL_DIR:-}" ]; then
    install_dir="$NIMODO_INSTALL_DIR"
  elif [ "$(id -u)" -eq 0 ]; then
    install_dir="/usr/local/bin"
  else
    install_dir="${HOME}/.local/bin"
  fi

  tmp_dir="$(mktemp -d)"
  trap 'rm -rf "$tmp_dir"' EXIT INT TERM

  info "Downloading ${BIN_NAME} ${tag} (${target})..."
  curl -fsSL "${base_url}/${archive_name}" -o "${tmp_dir}/${archive_name}" \
    || err "Failed to download ${base_url}/${archive_name}"

  if curl -fsSL "${base_url}/SHA256SUMS.txt" -o "${tmp_dir}/SHA256SUMS.txt" 2>/dev/null; then
    verify_checksum "${tmp_dir}/SHA256SUMS.txt" "$archive_name" "$tmp_dir"
  fi

  info "Extracting binary..."
  tar -xzf "${tmp_dir}/${archive_name}" -C "$tmp_dir"

  mkdir -p "$install_dir"
  if [ -f "${tmp_dir}/${archive_stem}/${BIN_NAME}" ]; then
    install -m 755 "${tmp_dir}/${archive_stem}/${BIN_NAME}" "${install_dir}/${BIN_NAME}"
  elif [ -f "${tmp_dir}/${BIN_NAME}" ]; then
    install -m 755 "${tmp_dir}/${BIN_NAME}" "${install_dir}/${BIN_NAME}"
  else
    err "Could not find '${BIN_NAME}' binary inside ${archive_name}."
  fi

  ok "Installed ${BIN_NAME} ${tag} to ${install_dir}/${BIN_NAME}"

  case ":${PATH}:" in
    *":${install_dir}:"*)
      ok "Ready! Run: nimodo .   (or: nimodo --web3 .)"
      ;;
    *)
      warn "${install_dir} is not in your PATH yet."
      printf "\nAdd this line to your ~/.bashrc or ~/.zshrc:\n"
      printf "  export PATH=\"%s:\$PATH\"\n\n" "$install_dir"
      printf "Then run: nimodo .\n"
      ;;
  esac
}

main "$@"
