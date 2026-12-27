# Shared by ./ship and ./release (sourced; expects ROOT to be set).
#
# This fork signs with its owner's Apple Development certificate. A stable
# certificate keeps the designated requirement the same across rebuilds, so
# macOS keeps Blood Hex's Microphone and Accessibility grants.
FORK_SIGNING_ID="${FORK_SIGNING_ID:-72VZDQC3WF}"
FORK_TEAM_ID="${FORK_TEAM_ID:-AP27Y5739T}"
FORK_BUNDLE_ID="com.kitlangton.blood-hex"
FORK_APP="$ROOT/.build/Blood Hex.app"

# `find-identity -v` still lists revoked certificates, flagged CSSMERR_*.
fork_identity_hash() {
  local hash
  hash="$(security find-identity -v -p codesigning | grep -v CSSMERR_ \
    | sed -n "s/^ *[0-9]*) \([0-9A-F]\{40\}\) \"Apple Development:.*($FORK_SIGNING_ID)\".*/\1/p" | head -n 1)"
  if [ -z "$hash" ]; then
    echo "No valid \"Apple Development: … ($FORK_SIGNING_ID)\" identity in the keychain." >&2
    return 1
  fi
  printf '%s\n' "$hash"
}

# fork_build <version> <build number>: builds, signs, and proves the app is
# ours and starts. macOS kills code signed by a revoked certificate at launch,
# which `codesign --verify` does not notice.
fork_build() {
  local identity requirement
  identity="$(fork_identity_hash)"
  bash "$ROOT/scripts/install-toolchain.sh"
  BLOOD_HEX_CODESIGN_ID="$identity" bash "$ROOT/scripts/bootstrap.sh"
  BLOOD_HEX_CODESIGN_ID="$identity" bash "$ROOT/scripts/build.sh" --release --fast --version "$1" --build-number "$2"
  requirement="anchor apple generic and identifier \"$FORK_BUNDLE_ID\" and certificate leaf[subject.OU] = \"$FORK_TEAM_ID\""
  codesign --verify --deep --strict -R="$requirement" "$FORK_APP"
  "$FORK_APP/Contents/MacOS/blood-hex" --version >/dev/null
}
