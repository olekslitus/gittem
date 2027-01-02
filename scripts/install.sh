#!/bin/sh
# Install gittem's `gm` and `gittem` commands from a GitHub release, checking the archive's SHA-256.
#
#   curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh
#
# Release builds: Linux and macOS, x86_64 and arm64. Elsewhere, build from a clone, GUI first
# (`cargo install --git` can't: gm embeds the built GUI, which isn't in the repository):
#   https://gittem.com/docs/guide/install/#build-from-source
#
# Environment:
#   GITTEM_VERSION       the release to install, e.g. 0.2.0 (default: the latest)
#   GITTEM_INSTALL_DIR   where to put the commands (default: ~/.local/bin)
#   GITTEM_RELEASES      where releases are downloaded from (default: the GitHub releases page)
set -eu

releases=${GITTEM_RELEASES:-https://github.com/olekslitus/gittem/releases}
dir=${GITTEM_INSTALL_DIR:-$HOME/.local/bin}
from_source=https://gittem.com/docs/guide/install/#build-from-source

fail() {
  echo "gittem install: $1" >&2
  exit 1
}

case "$(uname -s)" in
  Linux) os=unknown-linux-gnu ;;
  Darwin) os=apple-darwin ;;
  *) fail "no release build for $(uname -s); to build it from source: $from_source" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  arm64 | aarch64) arch=aarch64 ;;
  *) fail "no release build for $(uname -m); to build it from source: $from_source" ;;
esac
target=$arch-$os

version=${GITTEM_VERSION:-}
if [ -z "$version" ]; then
  # .../releases/latest redirects to .../releases/tag/v<version>.
  latest=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest") || fail "can't reach $releases"
  version=${latest##*/}
  case "$version" in v[0-9]*) ;; *) fail "no release found at $releases" ;; esac
fi
version=${version#v}
name=gittem-$version-$target

tmp=$(mktemp -d)
new=
trap 'rm -rf "$tmp" ${new:+"$new"}' EXIT
echo "Downloading gittem $version for $target"
curl -fsSL "$releases/download/v$version/$name.tar.gz" -o "$tmp/$name.tar.gz" || fail "no $name.tar.gz in release v$version"
curl -fsSL "$releases/download/v$version/$name.tar.gz.sha256" -o "$tmp/$name.tar.gz.sha256" || fail "no checksum for $name.tar.gz in release v$version"
if command -v sha256sum >/dev/null 2>&1; then
  sum=$(sha256sum "$tmp/$name.tar.gz")
else
  sum=$(shasum -a 256 "$tmp/$name.tar.gz")
fi
[ "${sum%% *}" = "$(cut -d ' ' -f 1 "$tmp/$name.tar.gz.sha256")" ] || fail "$name.tar.gz doesn't match its checksum; nothing was installed"
tar -xzf "$tmp/$name.tar.gz" -C "$tmp"

mkdir -p "$dir"
# Beside the installed ones, so that each is replaced in one step, also while it runs.
new=$(mktemp -d "$dir/.gittem-install.XXXXXX")
for b in gm gittem; do
  cp "$tmp/$name/$b" "$new/$b"
  chmod 0755 "$new/$b"
done
# A Linux with an older glibc, or with musl (Alpine), can't run the build: what is installed stays.
if ! said=$("$new/gm" --version 2>&1); then
  echo "$said" | head -n 3 >&2
  fail "gittem $version doesn't run here, so nothing was installed. On Linux it needs glibc 2.34 or newer, as in Ubuntu 22.04, Debian 12 and RHEL 9; to build it from source: $from_source"
fi
for b in gm gittem; do
  mv -f "$new/$b" "$dir/$b"
done
echo "Installed gm and gittem $version in $dir"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add $dir to your PATH to run them by name." ;;
esac
echo "Next: run \`gm up\` in a repository."
