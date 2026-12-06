# inkcore-mlua

**An internal crate of [inkemu](https://github.com/ermakov-oleg/inkemu), not for general use.** It exists only so that
`cargo install inkemu` builds the emulator with the same Lua number types as the Xteink X4 Pro.

A fork of [mlua](https://crates.io/crates/mlua) 0.12.2 by Aleksandr Orlenko and the rlua authors, on top of
[inkcore-mlua-sys](https://crates.io/crates/inkcore-mlua-sys) (Lua 5.5.1 with `LUA_32BITS`). Changes from upstream:

- `src/value.rs`: `Value::as_i64`, `as_f32`, `as_f64` and the integer/float comparisons convert from 32-bit
  `Integer`/`Number` instead of assuming 64-bit ones.
- `Cargo.toml`: renamed; `ffi` is `inkcore-mlua-sys`; only the `lua55` and `vendored` features, on by default; none of
  the optional features (async, serde, macros, module, ...) or their dependencies; no upstream tests.

The Rust change is `patches/lua32.patch` in the inkemu repository; `scripts/update-lua-fork.sh` rebuilds this crate
from upstream. The library is still named `mlua`.

License: MIT, like upstream (`LICENSE`).
