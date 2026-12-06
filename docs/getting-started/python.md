# Python and pytest

Install inkemu, run an app once from the command line, then write your first pytest test for it.

## Install

```bash
uv tool install inkemu      # or: pipx install inkemu
```

or as a dev dependency of your app project: `uv add --dev inkemu` (then prefix the commands with `uv run`). Your tests
import `Emu` from that project's environment.

Python 3.11+, macOS or Linux. Everything on this page runs headless; the desktop window has its own requirements, see
[The window](../guides/cli.md#the-window).

## Your first run

An app is a folder with `manifest.json` and `index.lua`; [`examples/hello`](https://github.com/ermakov-oleg/inkemu/tree/main/examples/hello)
is a small one with a lock screen (it is not in the package: clone the repository or copy the folder).

```bash
# one-shot, no window: numbered PNG shots and texts.json go to .emu/run
inkemu run examples/hello --fresh --time 2026-11-20T09:41 --steps "tap-text 'Tap me'; wait 61s; shot; texts"
```

`--fresh` starts from an empty app state and `--time` sets the virtual start time. The steps run in order: tap the
text "Tap me", let 61 seconds of virtual time pass, save a screenshot and print the texts on screen. Every command
and option is in [CLI and daemon](../guides/cli.md).

## Your first test

A pytest test for an app that fetches data (`apps/weather` stands for your own app), with the network answered from
recorded fixtures. Record the real answers once:

```bash
inkemu run apps/weather --net record --steps "wait 5s"    # once: real requests saved to tests/fixtures/<app_id>/net/
```

Then the test replays them:

```python
from inkemu import Emu


def test_weather(tmp_path):
    emu = Emu("apps/weather", state_dir=tmp_path / "state", start_time="2026-11-20T09:00:00")  # net="replay"
    emu.wait("5s")
    assert emu.has_text("Berlin")
    emu.tap_text("Refresh")
    assert emu.errors == []  # Lua tracebacks are collected, never raised
```

`state_dir` keeps the app's state inside the test's temporary folder, and `start_time` fixes the clock, so the test
depends neither on the day it runs nor on state left by an earlier run. `wait` jumps the virtual clock forward and fires the timers that come due. Keep
the recorded fixtures in the repository with your tests.

## Next steps

- [Tests and screenshots](../guides/testing.md): every `Emu` argument and member, screenshots, time and dialogs.
- [Network and fixtures](../guides/network.md): network modes, fixture files and secrets.
- [CLI and daemon](../guides/cli.md): drive a running app from the shell.
- [MCP for agents](../guides/mcp.md): let an AI agent drive the app.
- [Supported API](../reference/api.md): what an app can call.
