#!/usr/bin/env bash
# Builds target/release/sigil, then Sigil Notes.app around it. With --bin PATH it skips the build
# and bundles that executable instead. By default it hands the bundle to Rune's
# scripts/mac-app, which installs it in ~/Applications, registers the sigil:// scheme and launches
# it. Without --suffix it also links ~/.local/bin/sigil to the installed binary. With --out DIR
# it only writes the bundle there and touches nothing else.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
name="Sigil Notes"
id="io.github.morozred.sigil-notes"
bin="$root/target/release/sigil"
suffix="" out="" built_bin=1

usage() {
  echo "usage: scripts/bundle.sh [--suffix NAME] [--bin PATH] [--out DIR]" >&2
  echo "  --suffix  lane bundle: id and name get the suffix, so it never replaces the real app" >&2
  echo "  --bin     bundle this executable instead of building target/release/sigil" >&2
  echo "  --out     build the .app in DIR and stop, without installing or launching" >&2
  exit 2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --suffix) suffix="${2:?--suffix needs a name}"; shift 2 ;;
    --bin) bin="${2:?--bin needs a path}"; built_bin=0; shift 2 ;;
    --out) out="${2:?--out needs a folder}"; shift 2 ;;
    *) usage ;;
  esac
done

if [ -n "$suffix" ]; then
  [[ "$suffix" =~ ^[a-z0-9]+$ ]] || { echo "bundle.sh: --suffix is lowercase letters and digits" >&2; exit 2; }
  name="$name $suffix"
  id="$id.$suffix"
fi
if [ "$built_bin" = 1 ]; then
  (cd "$root" && cargo build --release -p sigil)
fi
[ -x "$bin" ] || { echo "bundle.sh: no executable at $bin; run cargo build --release -p sigil" >&2; exit 1; }

stage="$(mktemp -d "${TMPDIR:-/tmp}/sigil-bundle.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/sigil"
cp "$root/packaging/icon.icns" "$app/Contents/Resources/icon.icns"

version="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\(.*\)"/\1/p;}' "$root/Cargo.toml")"
python3 - "$app/Contents/Info.plist" "$root/packaging/Info.extra.plist" "$name" "$id" "$version" <<'PY'
import plistlib, sys
target, extra, name, bundle_id, version = sys.argv[1:]
info = dict(
    CFBundleName=name, CFBundleDisplayName=name, CFBundleIdentifier=bundle_id,
    CFBundleExecutable="sigil", CFBundleIconFile="icon", CFBundlePackageType="APPL",
    CFBundleShortVersionString=version, CFBundleVersion=version,
    LSMinimumSystemVersion="13.0", NSHighResolutionCapable=True,
    CFBundleURLTypes=[dict(CFBundleURLName=bundle_id, CFBundleURLSchemes=["sigil"])],
)
with open(extra, "rb") as file:
    info.update(plistlib.load(file))
with open(target, "wb") as file:
    plistlib.dump(info, file)
PY

# MAC_APP_SIGN names a signing identity; without it the bundle is signed ad hoc.
codesign --force --sign "${MAC_APP_SIGN:--}" "$app"

if [ -n "$out" ]; then
  mkdir -p "$out"
  rm -rf "${out:?}/$name.app"
  cp -R "$app" "$out/"
  echo "$out/$name.app"
  exit 0
fi

rev="$(sed -n 's/^rune = .*rev = "\([0-9a-f]*\)".*/\1/p' "$root/Cargo.toml" | head -1)"
rune_src="${RUNE_SRC:-}"
if [ -z "$rune_src" ]; then
  for candidate in "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/rune-*/"${rev:0:7}"; do
    [ -x "$candidate/scripts/mac-app" ] && rune_src="$candidate" && break
  done
fi
[ -x "${rune_src:-/nonexistent}/scripts/mac-app" ] || { echo "bundle.sh: set RUNE_SRC to a Rune checkout at $rev" >&2; exit 1; }
"$rune_src/scripts/mac-app" --name "$name" --id "$id" --exe sigil --scheme sigil --bundle "$app"

# Puts the installed app's CLI on $PATH as `sigil`. A lane bundle never takes the name.
if [ -z "$out" ] && [ -z "$suffix" ]; then
  mkdir -p "$HOME/.local/bin"
  ln -sfn "$HOME/Applications/$name.app/Contents/MacOS/sigil" "$HOME/.local/bin/sigil"
fi
