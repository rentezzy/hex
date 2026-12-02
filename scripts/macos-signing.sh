#!/bin/sh

# Sourced by the app and helper packagers.
#
# This fork signs with its owner's Apple Development certificate, never a
# Developer ID: the app is never distributed or notarized, and a stable
# certificate keeps the code signature's designated requirement the same
# across rebuilds, so macOS keeps Hex's Microphone and Accessibility grants.
#
# HEX_SIGNING_ID names the certificate by the ID in its common name
# ("Apple Development: Name (72VZDQC3WF)"). HEX_CODESIGN_IDENTITY overrides the
# lookup with any identity codesign accepts.
HEX_SIGNING_ID=${HEX_SIGNING_ID:-72VZDQC3WF}

# Print only the selected identity so callers can capture it without mixing
# diagnostics into codesign arguments. `find-identity -v` still lists revoked
# certificates (flagged CSSMERR_TP_CERT_REVOKED), so skip any flagged line.
hex_codesign_identity() {
  identity=${HEX_CODESIGN_IDENTITY:-}
  if [ -z "$identity" ]; then
    identity=$(security find-identity -v -p codesigning | grep -v CSSMERR_ | sed -n "s/.*\"\(Apple Development:.*($HEX_SIGNING_ID)\)\"/\1/p" | head -1)
  fi
  if [ -z "$identity" ]; then
    echo "No \"Apple Development: … ($HEX_SIGNING_ID)\" signing identity in the keychain. Set HEX_CODESIGN_IDENTITY." >&2
    return 1
  fi
  printf '%s\n' "$identity"
}

hex_version() {
  printf '%s\n' "${HEX_VERSION:-$(cargo metadata --no-deps --format-version 1 --manifest-path "$1/Cargo.toml" | jq -r '.packages[] | select(.name == "hex") | .version')}"
}

# CFBundleVersion from X.Y.Z (a prerelease shares its release's number).
hex_build_number() {
  if [ -n "${HEX_BUILD_NUMBER:-}" ]; then
    printf '%s\n' "$HEX_BUILD_NUMBER"
    return
  fi
  printf '%s\n' "${1%%-*}" | awk -F. '{ print ($1 * 10000) + ($2 * 100) + $3 }'
}
