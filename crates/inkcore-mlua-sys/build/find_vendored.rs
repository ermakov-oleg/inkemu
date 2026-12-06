#![allow(dead_code)]

// lua-src 551.0.2 folded in: its sources (with the LUA_32BITS luaconf.h) ship inside this crate
#[path = "lua_src.rs"]
mod lua_src;

pub fn probe_lua() {
    println!("cargo:rerun-if-changed=lua-5.5.1");
    lua_src::Build::new().build(lua_src::Lua55).print_cargo_metadata();
}
