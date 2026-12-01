#!/usr/bin/env bash
# Download one fixed official Lean release into a new, task-owned directory.
set -euo pipefail

if [[ "$#" -ne 1 || -z "$1" ]]; then
  echo "usage: install-lean.sh NEW_INSTALL_DIRECTORY" >&2
  exit 2
fi
if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  echo "This CI installer supports Linux x86_64 only." >&2
  exit 2
fi
destination="$1"
if [[ -e "$destination" ]]; then
  echo "Refusing to overwrite an existing installation directory." >&2
  exit 2
fi

archive_url="https://github.com/leanprover/lean4/releases/download/v4.19.0/lean-4.19.0-linux.tar.zst"
archive_sha256="6fe3ce97a58f44e2b3567d455b994eacec5bfe9ae7774f2a573444480ba813fe"
temporary="$(mktemp -d)"
trap 'rm -rf "$temporary"' EXIT

curl --proto '=https' --tlsv1.2 --fail --location --retry 2 \
  --connect-timeout 15 --max-time 240 --silent --show-error \
  --output "$temporary/lean.tar.zst" "$archive_url"
printf '%s  %s\n' "$archive_sha256" "$temporary/lean.tar.zst" | sha256sum --check --status
tar --zstd -xf "$temporary/lean.tar.zst" -C "$temporary"
test "$("$temporary/lean-4.19.0-linux/bin/lean" --short-version)" = "4.19.0"
mkdir -p "$(dirname "$destination")"
mv "$temporary/lean-4.19.0-linux" "$destination"
printf '%s\n' "$destination/bin/lean"
