#!/usr/bin/env bash
# Refreshes crates/inkcore-mlua and crates/inkcore-mlua-sys from upstream mlua, mlua-sys and lua-src with
# patches/*.patch (lua32: 32-bit Lua numbers; makeseed-syscall: no glibc 2.25 symbol). Our Cargo.toml, README.md,
# rustfmt.toml and build/find_vendored.rs stay as they are: bump the versions in them to the upstream ones below.
set -euo pipefail

cd "$(dirname "$0")/.."

MLUA=0.12.2
MLUA_SYS=0.13.0
LUA_SRC=551.0.2
LUA_DIR=lua-5.5.1

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/vendor"

fetch() {
    local name=$1 version=$2
    echo "update-lua-fork: downloading $name $version"
    curl -fsSL "https://static.crates.io/crates/$name/$name-$version.crate" | tar xz -C "$tmp"
    mv "$tmp/$name-$version" "$tmp/vendor/$name"
}

fetch mlua "$MLUA"
fetch mlua-sys "$MLUA_SYS"
fetch lua-src "$LUA_SRC"

for patch in patches/*.patch; do
    if ! git -C "$tmp" apply "$PWD/$patch"; then
        echo "update-lua-fork: $patch does not apply to mlua $MLUA / mlua-sys $MLUA_SYS / lua-src $LUA_SRC" >&2
        exit 1
    fi
done

sys=crates/inkcore-mlua-sys
rm -rf "$sys/src" "$sys/$LUA_DIR"
cp -R "$tmp/vendor/mlua-sys/src" "$sys/src"
cp -R "$tmp/vendor/lua-src/$LUA_DIR" "$sys/$LUA_DIR"
cp "$tmp/vendor/mlua-sys/build/"{main.rs,main_inner.rs,find_normal.rs} "$sys/build/"
cp "$tmp/vendor/lua-src/src/lib.rs" "$sys/build/lua_src.rs"
cp "$tmp/vendor/mlua/LICENSE" "$sys/LICENSE"
cp "$tmp/vendor/lua-src/LICENSE" "$sys/LICENSE-lua-src"
# Lua keeps its MIT notice at the end of lua.h
sed -n '/^\* Copyright (C) .* Lua.org, PUC-Rio/,/^\*\*\*\*\*/p' "$sys/$LUA_DIR/lua.h" | sed '$d; s/^\* \{0,1\}//' > "$sys/LICENSE-Lua"

mlua=crates/inkcore-mlua
rm -rf "$mlua/src"
cp -R "$tmp/vendor/mlua/src" "$mlua/src"
cp "$tmp/vendor/mlua/LICENSE" "$mlua/"

echo "update-lua-fork: done; check the diff, then cargo test"
