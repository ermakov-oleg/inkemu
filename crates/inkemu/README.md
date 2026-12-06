# inkemu

The `inkemu` command of [inkemu](https://github.com/ermakov-oleg/inkemu), an emulator of the Xteink X4 Pro InkApp
(XTOS Licorice) Lua host. One native binary runs an app in the browser, drives it step by step from a shell, and
serves the emulator to AI agents over MCP.

Install it in one of these ways:

```bash
uv add --dev inkemu-cli      # pinned in your app project; run it as `uv run inkemu ...`
uv tool install inkemu-cli   # or pipx install inkemu-cli
cargo install inkemu
```

or take a binary for macOS or Linux from [GitHub Releases](https://github.com/ermakov-oleg/inkemu/releases).

```bash
inkemu run examples/hello --fresh --steps "tap-text 'Tap me'; shot; texts"
inkemu window examples/hello    # the app in your browser
inkemu mcp                      # stdio MCP server: {"command": "inkemu", "args": ["mcp"]}
```

For pytest, the `inkemu` Python package has `Emu`. Documentation: <https://ermakov-oleg.github.io/inkemu/docs/>
