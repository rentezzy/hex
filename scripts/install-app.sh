#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
source_bundle=$("$root/scripts/build-app.sh")
# A bundle signed by anyone but the expected Apple Development certificate
# would lose Hex's Microphone and Accessibility grants, so refuse it.
. "$root/scripts/macos-signing.sh"
identity=$(hex_codesign_identity)
if ! codesign -d -r- "$source_bundle" 2>&1 | grep -qF "certificate leaf[subject.CN] = \"$identity\""; then
  echo "Refusing to install $source_bundle: it is not signed by $identity." >&2
  exit 1
fi
# macOS kills code signed by a revoked or untrusted certificate at launch, so
# prove the signed binary starts before it replaces a working Hex.
if ! "$source_bundle/Contents/MacOS/hex" --version >/dev/null 2>&1; then
  echo "Refusing to install $source_bundle: the signed app does not start. Check that \"$identity\" is not revoked (security verify-cert -p codeSign -R ocsp)." >&2
  exit 1
fi
install_dir="/Applications"
installed_bundle="$install_dir/$(basename "$source_bundle")"

stop_bundle() {
  bundle="$1"
  [ -d "$bundle" ] || return 0
  executable_name=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$bundle/Contents/Info.plist")
  executable="$bundle/Contents/MacOS/$executable_name"
  if ! LC_ALL=C pgrep -f "$executable" >/dev/null; then
    return 0
  fi
  LC_ALL=C pkill -TERM -f "$executable" || true
  attempts=30
  while LC_ALL=C pgrep -f "$executable" >/dev/null; do
    if [ "$attempts" -eq 0 ]; then
      echo "Timed out waiting for $executable to stop." >&2
      exit 1
    fi
    attempts=$((attempts - 1))
    sleep 1
  done
}

mkdir -p "$install_dir"
if [ -e "$installed_bundle" ] || [ -L "$installed_bundle" ]; then
  existing_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$installed_bundle/Contents/Info.plist" 2>/dev/null || true)
  # The Kit-signed com.kitlangton.hex2 build is the same Rust app under its old identity.
  case "$existing_id" in
    anomaly.hex | com.kitlangton.hex2) ;;
    *)
      echo "Refusing to replace $installed_bundle: it is not the Rust Hex app. Install the new app manually." >&2
      exit 1
      ;;
  esac
fi
staged_bundle="$install_dir/.$(basename "$source_bundle").installing"
rm -rf "$staged_bundle"
/usr/bin/ditto "$source_bundle" "$staged_bundle"
stop_bundle "$installed_bundle"
rm -rf "$installed_bundle"
mv "$staged_bundle" "$installed_bundle"
# -g launches Hex in the background so a rebuild never takes focus from
# whatever the owner is typing into.
/usr/bin/open -g "$installed_bundle"
echo "$installed_bundle"
