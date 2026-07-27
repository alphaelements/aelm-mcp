#!/usr/bin/env bash
# Sync the plugin/marketplace manifest versions to Cargo.toml's version.
#
# Cargo.toml is the single source of truth. This script propagates its version
# to the two hand-maintained manifests:
#   - plugin/.claude-plugin/plugin.json      ("version")
#   - .claude-plugin/marketplace.json        (plugins[].version)
#
# Releases here are `chore(release): vX.Y.Z` commits that touch Cargo.toml (and
# Cargo.lock) and no `.rs` file. lefthook's `test` command is globbed to `*.rs`,
# so `cargo test` — and with it the manifest-version assertions in
# tests/integration.rs — does not run on such a commit. This script is wired
# into lefthook *without* a glob so the check fires there too.
#
# Uses line-oriented replacement rather than a JSON round-trip so the
# hand-maintained formatting of these manifests survives byte-for-byte.
#
# Usage:
#   ./scripts/sync-plugin-version.sh          # fix mismatches in place
#   ./scripts/sync-plugin-version.sh --check  # exit 1 on mismatch, change nothing
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$SCRIPT_DIR")"
cd "$ROOT"

MODE="fix"
if [ "${1:-}" = "--check" ]; then
  MODE="check"
fi

python3 - "$MODE" <<'PYEOF'
import re
import sys

mode = sys.argv[1]

# The crate version is the first `version = "..."` under [package].
with open("Cargo.toml", encoding="utf-8") as f:
    cargo = f.read()
match = re.search(r'^\[package\]$(.*?)(?=^\[|\Z)', cargo, re.M | re.S)
if not match:
    sys.exit("Cargo.toml: no [package] section")
version_match = re.search(r'^version\s*=\s*"([^"]+)"', match.group(1), re.M)
if not version_match:
    sys.exit("Cargo.toml: no version under [package]")
root_version = version_match.group(1)

version_line = re.compile(r'^(\s*"version"\s*:\s*)"[^"]*"(,?\s*(?:\r?\n)?)$')

mismatches = []


def sync(path):
    with open(path, encoding="utf-8") as f:
        lines = f.readlines()

    changed = False
    for i, line in enumerate(lines):
        m = version_line.match(line)
        if not m:
            continue
        current = re.search(r'"version"\s*:\s*"([^"]*)"', line).group(1)
        if current == root_version:
            continue
        mismatches.append(f"{path}:{i + 1}: {current} != {root_version}")
        lines[i] = f'{m.group(1)}"{root_version}"{m.group(2)}'
        changed = True

    if changed and mode == "fix":
        with open(path, "w", encoding="utf-8") as f:
            f.writelines(lines)


for path in ("plugin/plugin.json", "plugin/.claude-plugin/plugin.json", ".claude-plugin/marketplace.json"):
    sync(path)

if not mismatches:
    print(f"Plugin manifests are in sync with Cargo.toml ({root_version}).")
    sys.exit(0)

if mode == "check":
    print(f"Plugin manifest versions are out of sync with Cargo.toml ({root_version}):")
    for m in mismatches:
        print(f"  {m}")
    print("Run ./scripts/sync-plugin-version.sh to fix.")
    sys.exit(1)

print(f"Synced plugin manifests to {root_version}:")
for m in mismatches:
    print(f"  {m}")
PYEOF
