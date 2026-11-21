#!/usr/bin/env bash
# Captures zocket for every docs/screens/<name>/ through `--screen NAME --snapshot`.
# Needs an X display (Xvfb is fine) and the dev server.
#   tools/screens/zocket.sh [target/release/zocket-ui] [name ...]
set -u
here="$(cd "$(dirname "$0")/../.." && pwd)"
bin="${1:-$here/target/release/zocket-ui}"
shift || true
names=("$@")
if [ ${#names[@]} -eq 0 ]; then
  names=($(ls "$here/docs/screens" | grep -v results.json))
fi
for name in "${names[@]}"; do
  out="$here/docs/screens/$name/zocket.png"
  ZOCKET_LANG=ja timeout 90 "$bin" --server "${ZOCKET_BASE_URL:-http://localhost:3000}" \
    --user admin --pass adminadmin --size 1280x800 --no-menu-bar \
    --screen "$name" --snapshot "$out" 2>/dev/null | grep -E '^SCREEN' || echo "SCREEN fail $name"
done
