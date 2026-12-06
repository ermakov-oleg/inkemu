# inkemu

You write a Lua app for the Xteink X4 Pro e-ink reader. inkemu runs it on your computer or in the browser, so you
can see it, drive it and test it without the reader at hand.

An app is a folder with `manifest.json` and `index.lua`, written for the "InkApp" host of the XTOS Licorice firmware.
inkemu renders its 480x800 1-bpp screen, runs it on virtual time and answers its network requests from recorded
responses.

[Open the emulator](https://ermakov-oleg.github.io/inkemu/){ .md-button .md-button--primary }
[Get started](getting-started/python.md){ .md-button }

![The hello example app: clock, battery and a tap counter](images/hello.png){ width="300" }
&nbsp;&nbsp;
![The lock screen of the hello example](images/lockscreen.png){ width="300" }

## Four ways to use it

- **In the browser.** Open an app from a GitHub link, a zip or a local folder. Nothing to install.
  See [In the browser](getting-started/browser.md).
- **In pytest.** The `Emu` class starts the app, taps, waits and reads the screen inside a test.
  See [Python and pytest](getting-started/python.md) and [Tests and screenshots](guides/testing.md).
- **From the command line.** `inkemu run` drives an app in one go and saves screenshots; `inkemu serve` keeps it
  running and takes commands from another shell. See [CLI and daemon](guides/cli.md), which also covers
  [the desktop window](guides/cli.md#the-window).
- **From an AI agent.** `inkemu-mcp` is an MCP server, so an agent can start the app, tap, wait and look at
  screenshots. See [MCP for agents](guides/mcp.md).

## How close it is to the reader

inkemu follows the official InkApp API contract 2.33.2. Where firmware 26112001 was measured on a reader and differs
from the contract, inkemu follows the reader ([Deviations from the contract](reference/deviations.md)). Some behaviour is
still unverified on the device (see ["Differences from the device"](reference/differences.md)), so treat inkemu as a
development aid, not as a reference of the firmware. What changed between releases is in
[Changelog](changelog.md).
