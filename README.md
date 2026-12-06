# inkemu

[![CI](https://github.com/ermakov-oleg/inkemu/actions/workflows/ci.yml/badge.svg)](https://github.com/ermakov-oleg/inkemu/actions/workflows/ci.yml)
[![PyPI](https://img.shields.io/pypi/v/inkemu)](https://pypi.org/project/inkemu/)
[![Python](https://img.shields.io/pypi/pyversions/inkemu)](https://pypi.org/project/inkemu/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/ermakov-oleg/inkemu/blob/main/LICENSE)

You write Lua apps for the Xteink X4 Pro e-ink reader; inkemu runs and tests them on your computer or in the browser.
It renders the app's 480x800 screen and drives it from a pytest test, the command line or an AI agent, with virtual
time and recorded network responses.

<p align="center">
  <img src="https://raw.githubusercontent.com/ermakov-oleg/inkemu/main/docs/images/hello.png" width="300" alt="The hello example app: clock, battery and a tap counter">
  &nbsp;&nbsp;
  <img src="https://raw.githubusercontent.com/ermakov-oleg/inkemu/main/docs/images/lockscreen.png" width="300" alt="The lock screen of the hello example">
</p>

**[Open in the browser](https://ermakov-oleg.github.io/inkemu/)** · **[Documentation](https://ermakov-oleg.github.io/inkemu/docs/)**

```bash
uv add --dev inkemu inkemu-cli   # in your app project: Emu for pytest and the inkemu command
uv run inkemu window examples/hello  # the app in your browser, served from your machine
```

The `inkemu` command is one native binary: `uv tool install inkemu-cli`, `cargo install inkemu`, or a download from
[GitHub Releases](https://github.com/ermakov-oleg/inkemu/releases). Agents reach it as an MCP server with
`inkemu mcp`.

A pytest test for the [hello example](https://github.com/ermakov-oleg/inkemu/tree/main/examples/hello), run from a clone of
the repository:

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

Learn more:

- Getting started: [in the browser](https://ermakov-oleg.github.io/inkemu/docs/getting-started/browser/),
  [Python and pytest](https://ermakov-oleg.github.io/inkemu/docs/getting-started/python/)
- Guides: [tests and screenshots](https://ermakov-oleg.github.io/inkemu/docs/guides/testing/),
  [CLI and daemon](https://ermakov-oleg.github.io/inkemu/docs/guides/cli/),
  [MCP for agents](https://ermakov-oleg.github.io/inkemu/docs/guides/mcp/)
- [Supported API](https://ermakov-oleg.github.io/inkemu/docs/reference/api/)
- [Differences from the device](https://ermakov-oleg.github.io/inkemu/docs/reference/differences/)
- [Migration](https://ermakov-oleg.github.io/inkemu/docs/migration/)
- [Changelog](https://ermakov-oleg.github.io/inkemu/docs/changelog/)
- Working on inkemu itself: [CONTRIBUTING.md](https://github.com/ermakov-oleg/inkemu/blob/main/CONTRIBUTING.md)

API notes from [omer-faruq-xteink/touch-licorice-apps](https://github.com/omer-faruq-xteink/touch-licorice-apps) and
kycube/x4pro-emu. MIT licence, see [LICENSE](https://github.com/ermakov-oleg/inkemu/blob/main/LICENSE).
