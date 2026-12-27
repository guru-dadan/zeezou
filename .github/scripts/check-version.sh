#!/usr/bin/env bash
# Decides whether the version in Cargo.toml may be built and released.
#
# It is accepted only when it is higher than every version that was built before.
# A build is recorded as a git tag named v<version>, such as v0.0.1.
# Run it from the root of the repository, with all tags fetched.
set -euo pipefail

fail() {
  echo "::error title=Version rejected::$1"
  exit 1
}

# The first "version" line inside the [workspace.package] section of Cargo.toml.
# A single crate with a [package] section works too.
version=$(awk '
  /^\[(workspace\.)?package\]/ { in_package = 1; next }
  /^\[/          { in_package = 0 }
  in_package && /^version[ \t]*=/ {
    if (match($0, /"[^"]+"/)) { print substr($0, RSTART + 1, RLENGTH - 2); exit }
  }' Cargo.toml)

[ -n "$version" ] || fail "Cannot find the version in Cargo.toml."

number='(0|[1-9][0-9]*)'
[[ "$version" =~ ^$number\.$number\.$number$ ]] ||
  fail "Version '$version' must be three numbers, such as 0.0.2. Suffixes like -beta are not supported."

if git rev-parse --quiet --verify "refs/tags/v$version" > /dev/null; then
  fail "Version $version was already built (the tag v$version exists). Raise the version in Cargo.toml and Cargo.lock, push it, then run this again."
fi

# The highest version built so far. Tags that are not v<number>.<number>.<number> are ignored.
latest=$(git tag --list 'v*' | sed -nE "s/^v($number\.$number\.$number)\$/\1/p" | sort -V | tail -n 1)

if [ -n "$latest" ]; then
  highest=$(printf '%s\n%s\n' "$latest" "$version" | sort -V | tail -n 1)
  [ "$highest" = "$version" ] ||
    fail "Version $version is lower than the last build, $latest. Use a version above $latest."
fi

echo "Version $version is accepted. Last build: ${latest:-none}."
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "version=$version" >> "$GITHUB_OUTPUT"
fi
