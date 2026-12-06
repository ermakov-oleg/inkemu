#!/usr/bin/env bash
# Refreshes crates/inkcore-mlua and crates/inkcore-mlua-sys from upstream mlua, mlua-sys and lua-src with
# patches/lua32.patch (32-bit Lua numbers). Our Cargo.toml, rustfmt.toml and build/find_vendored.rs stay as they are;
# bump the fork versions in their Cargo.toml to the upstream ones below.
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

if ! git -C "$tmp" apply "$PWD/patches/lua32.patch"; then
    echo "update-lua-fork: patches/lua32.patch does not apply to mlua $MLUA / mlua-sys $MLUA_SYS / lua-src $LUA_SRC" >&2
    exit 1
fi

sys=crates/inkcore-mlua-sys
rm -rf "$sys/src" "$sys/$LUA_DIR"
cp -R "$tmp/vendor/mlua-sys/src" "$sys/src"
cp -R "$tmp/vendor/lua-src/$LUA_DIR" "$sys/$LUA_DIR"
cp "$tmp/vendor/mlua-sys/build/"{main.rs,main_inner.rs,find_normal.rs} "$sys/build/"
cp "$tmp/vendor/lua-src/src/lib.rs" "$sys/build/lua_src.rs"
cp "$tmp/vendor/mlua-sys/README.md" "$sys/README.md"
cp "$tmp/vendor/mlua/LICENSE" "$sys/LICENSE"

mlua=crates/inkcore-mlua
rm -rf "$mlua/src"
cp -R "$tmp/vendor/mlua/src" "$mlua/src"
cp "$tmp/vendor/mlua/"{README.md,LICENSE} "$mlua/"

echo "update-lua-fork: done; check the diff, then cargo test"
