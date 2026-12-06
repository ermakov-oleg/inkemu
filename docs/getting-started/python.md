# Python and pytest

Install inkemu, run an app once from the command line, then write your first pytest test for it.

## Install

In your app project, add two dev dependencies: the `inkemu` library with `Emu` for your tests, and `inkemu-cli`, the
`inkemu` command.

```bash
uv add --dev inkemu inkemu-cli
```

Run the commands with `uv run` (`uv run inkemu run ...`), so the project's pinned version runs. The command also
installs with Cargo or as a ready binary; see [Install](../guides/cli.md#install).

Python 3.11+, macOS or Linux. Everything on this page runs headless; [the window](../guides/cli.md#the-window) is a
page in your browser.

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

A pytest test for the hello example, run from a clone of the repository:

```python
from inkemu import Emu


def test_hello(tmp_path):
    emu = Emu("examples/hello", state_dir=tmp_path / "state", start_time="2026-11-20T09:41:00")
    emu.tap_text("Tap me")
    assert emu.has_text("Taps: 1")
    emu.wait("61s")  # virtual time: no real waiting
    assert emu.has_text("09:42")
    assert emu.errors == []  # Lua errors are collected, never raised
```

`state_dir` keeps the app's state inside the test's temporary folder, and `start_time` fixes the clock, so the test
depends neither on the day it runs nor on state left by an earlier run. `wait` jumps the virtual clock forward and
fires the timers that come due.

## A test with recorded network

For an app that fetches data (`apps/weather` stands for your own app), the network is answered from recorded
fixtures. Record the real answers first:

```bash
inkemu run apps/weather --net record --steps "wait 5s"    # real requests saved to tests/fixtures/<app_id>/net/
```

Then the test replays them (`net="replay"` is the default):

```python
def test_weather(tmp_path):
    emu = Emu("apps/weather", state_dir=tmp_path / "state", start_time="2026-11-20T09:00:00")
    emu.wait("5s")
    assert emu.has_text("Berlin")
    assert emu.errors == []
```

Keep the recorded fixtures in the repository with your tests. Modes and fixture files are in
[Network and fixtures](../guides/network.md).

## Next steps

- [Tests and screenshots](../guides/testing.md): the `Emu` arguments and the main members, screenshots, time and dialogs.
- [Network and fixtures](../guides/network.md): network modes, fixture files and secrets.
- [CLI and daemon](../guides/cli.md): drive a running app from the shell.
- [MCP for agents](../guides/mcp.md): let an AI agent drive the app.
- [Supported API](../reference/api.md): what an app can call.
