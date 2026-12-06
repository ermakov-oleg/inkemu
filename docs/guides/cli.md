# CLI and daemon

The `inkemu` command runs an app from the shell, without writing Python. Pick the command by what you need:

- `inkemu run` runs a list of steps once, saves the screenshots and texts, and exits. Use it in scripts and for a
  quick look at an app.
- `inkemu serve` keeps the app running without a window and takes one command at a time from another shell.
- `inkemu window` shows the app in a desktop window; see [The window](#the-window).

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
inkemu window APP       # Tk window + command daemon
inkemu window examples/hello          # a window: click = tap, drag = swipe, arrows/Enter/Esc = side buttons
```

`inkemu window` takes the common options and `--port`. It runs the command daemon as well, so the client commands work
with it.

Everything is headless except the window, which needs Tk (`python3-tk` on Debian/Ubuntu).

!!! note
    CI runs on uv-managed Pythons (Tk 9); with the python.org builds (Tk 8.6) the window has been seen to crash on
    macOS 26.

### Window keys

Mouse: click = tap, drag = swipe, long press = hold. Arrows = side buttons, Enter = ok, Esc = back,
`L` lock/unlock, `R` reload the app, `]` +1 minute, `}` +1 hour, `S` save a screenshot, `P` pause/resume the clock.

### Dialogs and shots in the window

The window shows the same dialogs as native Tk dialogs instead; it edits in a modal text box and sends no input to
the app meanwhile. There, and in the page's text field, the submitted value replaces an edit's text (it starts
prefilled) before the confirm key, while `type` appends to it.

Screenshots differ from the headless ones, which are always PNG. `inkemu window` (still Python, Pillow) writes the
format the extension names.

Remote commands freeze the window clock until `resume` or `P`; see
[Differences from the device](../reference/differences.md).
