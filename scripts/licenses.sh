#!/bin/sh
# The licences of the crates that are compiled into loomcc and loomcc-emu.
set -eu
cd "$(dirname "$0")/.."
cargo vendor --quiet --locked target/vendor > /dev/null 2>&1
cargo tree --locked -p loomcc -p loomcc-emu -e normal --prefix none --format '{p}|{l}' |
  grep -v '^loomcc' | sed 's/ (\*)$//' | sort -u |
  while IFS='|' read -r crate licence; do
    [ -n "$crate" ] || continue
    crate_name=${crate%% *}
    printf '==== %s (%s)\n\n' "$crate" "$licence"
    cat "target/vendor/$crate_name"/LICENSE-MIT* "target/vendor/$crate_name"/LICENSE 2> /dev/null || true
    printf '\n'
  done
