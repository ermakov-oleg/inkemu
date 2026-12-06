#!/usr/bin/env bash
# Stage the Pages artifact: the emulator at the root, the documentation under docs/.
set -euo pipefail
export NO_MKDOCS_2_WARNING=1

if [ $# -ne 1 ]; then
    echo "usage: scripts/stage-pages.sh OUT_DIR" >&2
    exit 2
fi
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
cd "$(dirname "$0")/.."

if [ ! -d web/core ]; then
    echo "web/core is missing: run scripts/build-web.sh first" >&2
    exit 1
fi

tar -C web --exclude=./tests --exclude=./package.json --exclude=node_modules -cf - . | tar -C "$OUT" -xf -
uv run --locked --only-group docs mkdocs build --strict --site-dir "$OUT/docs"

for f in index.html .nojekyll core/inkcore_wasm.wasm docs/index.html docs/changelog/index.html; do
    [ -e "$OUT/$f" ] || { echo "missing in the artifact: $f" >&2; exit 1; }
done
[ ! -e "$OUT/tests" ] || { echo "tests/ leaked into the artifact" >&2; exit 1; }

find "$OUT" -maxdepth 2 | sort
