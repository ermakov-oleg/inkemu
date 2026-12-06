# CLI and daemon

The `inkemu` command runs an app from the shell, without writing Python. Pick the command by what you need:

- `inkemu run` runs a list of steps once, saves the screenshots and texts, and exits. Use it in scripts and for a
  quick look at an app.
- `inkemu serve` keeps the app running without a window and takes commands from another shell.
- `inkemu window` shows the app in a desktop window; see [The window](#the-window).

## Install

`inkemu` is one native binary for macOS (arm64, x86_64) and Linux (x86_64, aarch64), with no Python needed to run
it. Install it in one of three ways:

- From PyPI, as the `inkemu-cli` package. As a dev dependency of your app project it is pinned with the project,
  and `uv run inkemu ...` runs that version; `uv tool` or `pipx` put it on your `PATH` instead:

    ```bash
    uv add --dev inkemu-cli
    uv tool install inkemu-cli   # or: pipx install inkemu-cli
    ```

- With Cargo, built from source on your machine:

    ```bash
    cargo install inkemu
    ```

- As a ready binary: download the archive for your platform from
  [GitHub Releases](https://github.com/ermakov-oleg/inkemu/releases), unpack it and put `inkemu` on your `PATH`.

`inkemu-cli` has only the command. For `Emu` in pytest, add the `inkemu` package too; see
[Python and pytest](../getting-started/python.md).

## Commands

```bash
inkemu run APP --steps "..."   # one-shot, no window
inkemu serve APP        # headless daemon in the foreground
```

## Common options

`--net replay|record|live` (default `replay`), `--fresh` (wipe the app state first),
`--time ISO8601` (virtual start time), `--state DIR`, `--fixtures DIR`. `run` also takes `--steps` and `--out DIR`
(default `.emu/run`: numbered `NNN.png` shots and `texts.json`), prints shot paths and the output of `texts`, `log`
and `state` steps as they run, and exits 1 if the app raised a Lua error. `window` and `serve` take `--port`
(default 7480, `0` = any free port).

The steps of `--steps` are the verbs below, separated by `;`:

```bash
inkemu run examples/hello --fresh --time 2026-11-20T09:41 --steps "tap-text 'Tap me'; wait 61s; shot; texts"
```

The network modes and fixtures are in [Network and fixtures](network.md), the state directory in
[State on disk](../reference/state.md).

## Client commands

While a daemon runs, the same verbs work as client commands (`inkemu tap-text 'Tap me'`):

`tap X Y`, `tap-text TEXT`, `double-tap X Y`, `swipe up|down|left|right`, `hold X Y [MS]`,
`key up|down|left|right|ok|back`, `type TEXT`, `answer yes|no`, `wait DURATION` (`500ms`, `61s`, `2m`),
`lock`, `unlock`, `reload`, `restart`, `shot [PATH]`, `texts`, `log`, `state`, `resume`, `stop`.

```bash
inkemu serve examples/hello --fresh   # in one shell
inkemu tap-text 'Tap me'              # in another
inkemu texts
inkemu stop
```

`tap-text` taps the last drawn occurrence of the text; if it is not on screen it fails and lists the visible texts.
Every input advances virtual time by 350 ms.

## Screenshots

`shot` and `run` write PNG whatever the extension of the path.

## Dialogs

An open dialog (`ctx.dialog:confirm`, `ctx.input:text`/`edit`, the host's "Leave app?") is drawn as a plate with its
title, text or field and `Yes`/`No` or `OK`/`Cancel`, so it shows in shots and `texts`. While it is open, input does
not reach the app (the log says so); tapping a button (`tap-text Yes`) answers it, as do `answer` and `type`;
`key back` ends an `edit` as Back. A docked `edit` is the exception: pointers above the keyboard and outside its
`rect`, and the arrow keys, reach the app (see [Differences from the device](../reference/differences.md)).

## Daemon protocol

Daemon discovery goes through `<state root>/daemon.json` (`{"port":7480,"pid":1234,"app":"hello","window":false}`).
The client sends `POST /cmd` to `127.0.0.1:PORT` with `Content-Type: application/json` and a body such as
`{"cmd": "tap", "args": {"x": 10, "y": 20}}`. `args` is an object (or absent/`null`) with typed values: integers for
`x`, `y` and `ms`, strings for `text`, `path`, `direction` and `key`, `true`/`false` or `"yes"`/`"no"` for `answer`,
and a string like `"61s"` or an integer of milliseconds for `duration`. The reply is the command's result as JSON
(`ok`, `error`, `texts`, `log_tail`, `errors`, `warnings`, `status`, `shot`, plus `log` for `log`).

## The window

```bash
inkemu window examples/hello            # starts the daemon and opens http://127.0.0.1:7480/ in your browser
inkemu window examples/hello --no-open  # only prints the address (over SSH, in CI)
```

`inkemu window` is the command daemon plus the [browser page](../getting-started/browser.md), served by the daemon
from inside the `inkemu` binary at `http://127.0.0.1:<port>/`. It takes the common options and `--port`, and the
client commands and MCP tools work with it as with `serve`. Nothing but a browser is needed.

- Time runs 1:1. A remote command (a client verb, an MCP tool) freezes it, so a screenshot is stable, and the page
  shows "paused (remote)"; `inkemu resume`, or `P` on the page, lets it run again.
- Closing the tab leaves the emulator running. Ctrl+C (also SIGTERM, or SIGHUP when the terminal closes),
  `inkemu stop`, MCP `emu_stop` or the page's Stop button end it, after `on_leave` runs and the state is saved.
- `inkemu window APP` again for the same app only prints the address and opens the page again; its options are
  ignored (it says so on stderr), so `inkemu stop` first to start with others.
- `inkemu serve` serves the same page, without real time and without opening a browser: open its address to watch an
  agent drive the app.

### Window keys

Mouse: click = tap, double click = double tap, drag = swipe, long press = hold. Arrows = side buttons, Enter = ok,
Esc = back, `L` lock/unlock, `R` reload the app, `]` +1 minute, `}` +1 hour, `P` pause/resume the clock,
`Y`/`N` answer a confirm, `S` save a screenshot to `<state>/shots/<YYYYmmdd-HHMMSS>.png`.

### Dialogs in the window

The page shows the same plates as shots do; a text or edit dialog also gets a text field under the screen (Enter =
OK, Esc = Cancel). The submitted value replaces an edit's text (it starts prefilled) before the confirm key, while
`type` appends to it. Real time keeps running while a dialog is open.

See also [Differences from the device](../reference/differences.md).
