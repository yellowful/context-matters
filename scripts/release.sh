#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<EOF
Usage: ./scripts/release.sh <version> [--bundle]

Examples:
  ./scripts/release.sh 0.1.0
  ./scripts/release.sh 0.2.0 --bundle

Steps performed:
  1. Validate SemVer format and clean git working tree
  2. Verify CHANGELOG.md contains an entry for [<version>]
  3. Update Cargo.toml version and sync Cargo.lock
  4. Run cargo fmt -- --check, cargo clippy, and cargo test
  5. Create release commit (if changed) and annotated git tag v<version>
  6. Optionally build macOS .app + .zip when --bundle is passed
EOF
}

if [[ $# -lt 1 || "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  usage
  exit 0
fi

VERSION="$1"
shift

BUNDLE=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --bundle)
      BUNDLE=true
      ;;
    *)
      echo "Error: unknown option '$1'" >&2
      usage
      exit 1
      ;;
  esac
  shift
done

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
  echo "Error: '$VERSION' is not a valid SemVer version (e.g. 0.1.0)." >&2
  exit 1
fi

TAG="v${VERSION}"

if [[ -n "$(git status --porcelain)" ]]; then
  echo "Error: git working tree is not clean. Commit or stash your changes first." >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null; then
  echo "Error: git tag '${TAG}' already exists." >&2
  exit 1
fi

if ! grep -Eq "^## \[${VERSION}\]" CHANGELOG.md; then
  echo "Error: CHANGELOG.md does not contain a '## [${VERSION}]' section." >&2
  echo "Please add release notes for ${VERSION} to CHANGELOG.md before releasing." >&2
  exit 1
fi

CURRENT_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
if [[ "$CURRENT_VERSION" != "$VERSION" ]]; then
  echo "Updating Cargo.toml version: ${CURRENT_VERSION} -> ${VERSION}"
  sed -i '' -E "0,/^version = \".*\"/s//version = \"${VERSION}\"/" Cargo.toml
  cargo metadata --format-version 1 >/dev/null
else
  echo "Cargo.toml is already at version ${VERSION}"
fi

echo "Running verification checks..."
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test

if [[ -n "$(git status --porcelain)" ]]; then
  git add Cargo.toml Cargo.lock
  git commit -m "chore(release): ${TAG}"
fi

git tag -a "${TAG}" -m "Release ${TAG}"
echo "Created git tag ${TAG}."

if [[ "$BUNDLE" == "true" ]]; then
  echo "Building macOS bundle..."
  ./scripts/bundle-macos.sh
fi

echo ""
echo "Release ${TAG} is ready!"
echo "Next steps:"
echo "  git push origin main --follow-tags"
