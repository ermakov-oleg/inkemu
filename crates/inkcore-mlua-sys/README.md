# inkcore-mlua-sys

**An internal crate of [inkemu](https://github.com/ermakov-oleg/inkemu), not for general use.** It exists only so that
`cargo install inkemu` builds the emulator with the same Lua number types as the Xteink X4 Pro.

A fork of [mlua-sys](https://crates.io/crates/mlua-sys) 0.13.0 by Aleksandr Orlenko with
[lua-src](https://crates.io/crates/lua-src) 551.0.2 (Lua 5.5.1 by Lua.org, PUC-Rio) folded in. Changes from upstream:

- Lua is compiled with `LUA_32BITS` (`lua-5.5.1/luaconf.h`): 32-bit integers and 32-bit floats, as on the device.
- The bindings match: `lua_Integer = i32`, `lua_Unsigned = u32`, `lua_Number = f32` (`src/lua55/lua.rs`).
- On Linux `luaL_makeseed` calls the `getrandom` syscall through `syscall()` instead of glibc's `getrandom()`, which
  needs glibc 2.25, so the binary links against the glibc 2.17 of manylinux2014 (`src/lua55/lauxlib.rs`).
- lua-src's build code is `build/lua_src.rs` and its Lua 5.5.1 sources sit in this crate, so `build/find_vendored.rs`
  builds them without a separate lua-src crate.
- `Cargo.toml`: renamed; only the `lua55` and `vendored` features, on by default; no LuaJIT/Luau dependencies; no
  upstream tests.

The C and Rust changes are `patches/lua32.patch` and `patches/makeseed-syscall.patch` in the inkemu repository;
`scripts/update-lua-fork.sh` rebuilds this crate from upstream. The library is still named `mlua_sys`.

License: MIT, like upstream: `LICENSE` (mlua), `LICENSE-lua-src`, `LICENSE-Lua`.
