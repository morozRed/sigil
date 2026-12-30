#!/usr/bin/env bash
# Builds Sigil with Blood and puts Sigil Notes.app around it. By default it installs the app in
# ~/Applications, links ~/.local/bin/sigil to it and launches it.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
name="Sigil Notes"
id="io.github.morozred.sigil-notes"
bin="$root/blood/out/sigil"
suffix="" out="" build=1

usage() {
  echo "usage: scripts/bundle.sh [--suffix NAME] [--bin PATH] [--out DIR]" >&2
  echo "  --suffix  a bundle of its own: id and name get the suffix, so it never replaces the real app" >&2
  echo "  --bin     bundle this executable instead of building one" >&2
  echo "  --out     write the .app in DIR and stop, without installing or launching" >&2
  exit 2
}
die() { echo "bundle.sh: $*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --suffix) suffix="${2:?--suffix needs a name}"; shift 2 ;;
    --bin) bin="${2:?--bin needs a path}"; build=0; shift 2 ;;
    --out) out="${2:?--out needs a folder}"; shift 2 ;;
    *) usage ;;
  esac
done

if [ -n "$suffix" ]; then
  [[ "$suffix" =~ ^[a-z0-9]+$ ]] || die "--suffix is lowercase letters and digits"
  name="$name $suffix"
  id="$id.$suffix"
fi
if [ "$build" = 1 ]; then
  blood="$(command -v blood || echo "$HOME/.blood/bin/blood")"
  [ -x "$blood" ] || die "Blood is not installed. See the README."
  (cd "$root/blood" && mkdir -p out && "$blood" build sigil.main -o "$bin" >&2)
fi
[ -x "$bin" ] || die "no executable at $bin"

stage="$(mktemp -d "${TMPDIR:-/tmp}/sigil-bundle.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/fonts"
cp "$bin" "$app/Contents/MacOS/sigil"
cp "$root/packaging/icon.icns" "$app/Contents/Resources/icon.icns"
cp "$root"/blood/fonts/* "$app/Contents/Resources/fonts/"

version="$(sed -n 's/^    version: "\(.*\)"$/\1/p' "$root/blood/package.blood")"
[ -n "$version" ] || die "no version in blood/package.blood"
sed -e "s/@NAME@/$name/g" -e "s/@ID@/$id/g" -e "s/@VERSION@/$version/g" \
  "$root/packaging/Info.plist" > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"

# MAC_APP_SIGN names a signing identity. Without it the bundle is signed ad hoc.
codesign --force --sign "${MAC_APP_SIGN:--}" "$app"

if [ -n "$out" ]; then
  mkdir -p "$out"
  rm -rf "${out:?}/$name.app"
  cp -R "$app" "$out/"
  echo "$out/$name.app"
  exit 0
fi

target="$HOME/Applications/$name.app"
mkdir -p "$HOME/Applications"
# A panel that still runs holds the lock, and the new one could not start.
if [ -x "$target/Contents/MacOS/sigil" ]; then "$target/Contents/MacOS/sigil" quit || true; fi
rm -rf "$target"
cp -R "$app" "$target"
if [ -z "$suffix" ]; then
  mkdir -p "$HOME/.local/bin"
  ln -sfn "$target/Contents/MacOS/sigil" "$HOME/.local/bin/sigil"
fi
open "$target"
echo "$target"
