# Shared by ./ship and ./release (sourced; expects ROOT to be set).
#
# This fork signs with its owner's Apple Development certificate. A stable
# certificate keeps the designated requirement the same across rebuilds, so
# macOS keeps Hex's Microphone and Accessibility grants.
FORK_SIGNING_ID="${FORK_SIGNING_ID:-72VZDQC3WF}"
FORK_TEAM_ID="${FORK_TEAM_ID:-AP27Y5739T}"
FORK_BUNDLE_ID="anomaly.hex"
FORK_APP="$ROOT/.build/Hex.app"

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
  BLOOD_HEX_CODESIGN_ID="$identity" bash "$ROOT/scripts/build.sh" --release --fast --name Hex --id "$FORK_BUNDLE_ID" --version "$1" --build-number "$2"
  requirement="anchor apple generic and identifier \"$FORK_BUNDLE_ID\" and certificate leaf[subject.OU] = \"$FORK_TEAM_ID\""
  codesign --verify --deep --strict -R="$requirement" "$FORK_APP"
  "$FORK_APP/Contents/MacOS/hex" --version >/dev/null
}

# The next v4.0.x: one past the highest published on origin.
fork_next_version() {
  local last
  last="$(git ls-remote --tags origin "refs/tags/v4.0.*" | sed -n 's|.*refs/tags/v4\.0\.\([0-9][0-9]*\)$|\1|p' | sort -n | tail -n 1)"
  if [ -n "$last" ]; then printf '4.0.%s\n' "$((last + 1))"; else printf '4.0.0\n'; fi
}
