# Tests and screenshots

This page covers the `Emu` class: how to start an app in a test, drive it, move its clock, read the screen and check
for errors. For a first test, see [Python and pytest](../getting-started/python.md).

## Start an app

```python
from inkemu import Emu


def test_app(tmp_path):
    emu = Emu("apps/weather", state_dir=tmp_path / "state", start_time="2026-11-20T09:00:00")
```

The first argument is the app folder. Everything else is a keyword argument:

| Argument | Default | Meaning |
| --- | --- | --- |
| `state_dir` | `<state root>/<app_id>` | The app's state on disk. Give each test its own, e.g. under `tmp_path`. See [State on disk](../reference/state.md). |
| `start_time` | now | Virtual start time: an ISO 8601 string or a `datetime`. With an offset it is converted to local time. |
| `net` | `"replay"` | `"replay"`, `"record"` or `"live"`. See [Network and fixtures](network.md). |
| `fixtures_dir` | `tests/fixtures/<app_id>` | Recorded network answers (`net/`), `reader.json` and the files `--fresh` seeds. |
| `fonts_dir` | `$INKEMU_FONTS`, else the bundled DejaVu Sans | A folder with the reader's `small.bdf`, `medium.bdf` and `large.bdf`. See [Reader fonts](fonts.md). |
| `firmware_api` | `(2, 33)` | Only affects the manifest check and `ctx.api`; the API surface is always 2.33. |
| `fresh` | `False` | Wipe the app state first, as `--fresh` does. |
| `seed_files` | the value of `fresh` | Seed `files/` from `<fixtures dir>/files/`. |
| `secrets_file` | `<state root>/secrets.json` | Values to keep out of recorded fixtures. See [Network and fixtures](network.md). |
| `random_seed` | none | An integer or a string that seeds `ctx.random`; without it the seed is random. |

## Members

| Group | Members |
| --- | --- |
| Input | `emu.tap(x, y)`, `emu.double_tap(x, y)`, `emu.hold(x, y, ms=800)`, `emu.swipe(direction)` (`up`, `down`, `left`, `right`), `emu.key(name)` (`up`, `down`, `left`, `right`, `ok`, `back`), `emu.tap_text(text)` (raises `LookupError` when the text is not on screen) |
| Dialogs | `emu.answer(ok)`, `emu.type_text(text)` |
| Time | `emu.wait(ms)`, `emu.advance(ms)` |
| Lifecycle | `emu.lock()`, `emu.unlock()`, `emu.restart()` |
| Screen | `emu.texts()`, `emu.has_text(s)`, `emu.shot()` (a Pillow image), `emu.save_shot(path)`, `emu.raw_frame()` |
| State and log | `emu.status()`, `emu.errors`, `emu.warnings`, `emu.log` |

`emu.texts()` returns one dict per drawn text with `text`, `x`, `y`, `w`, `h` and `font`. `emu.has_text(s)` is true
when `s` is part of any of them.

## Time

The clock is virtual:

- `emu.wait(ms)` jumps forward: timers fire and `clock:now().revision` changes. It takes milliseconds or a string
  such as `"500ms"`, `"61s"` or `"2m"`.
- `emu.advance(ms)` moves time without bumping `clock:now().revision`, as real time passing would.
- Every input also moves the clock by 350 ms, as the [CLI verbs](cli.md#client-commands) do.

## Screenshots

`emu.shot()` returns the screen as a Pillow image, with the error overlay, toasts and dialogs drawn over the app. It
is mode `"1"`, or mode `"L"` for a gray frame. `emu.save_shot(path)` saves it and returns the path.
`emu.raw_frame()` is the app's own frame in mode `"1"`, without the overlays. The details for gray frames are under
[Gray frames](../reference/api.md#gray-frames).

```python
emu.tap_text("Refresh")
emu.save_shot(tmp_path / "after-refresh.png")
```

`emu.status()["refresh"]` is the waveform of the last app frame presented (`"partial"`, `"full"` or `"gray"`) and
`emu.status()["refreshes"]` the waveforms of the last 64. The rules are under
[Frames and refresh](../reference/api.md#frames-and-refresh).

## Errors and the log

A Lua error does not raise in your test. It is collected in `emu.errors`, so end a test with
`assert emu.errors == []`. `emu.warnings` holds the warnings and `emu.log` the full log.

## Dialogs

An open dialog (`ctx.dialog:confirm`, `ctx.input:text` or `edit`, the host's "Leave app?") is drawn as a plate, so it
shows in `emu.shot()` and `emu.texts()`. While it is open, input does not reach the app, except what a docked `edit`
lets through (pointers above the keyboard and outside its `rect`, and the arrow keys). Answer it with
`emu.answer(True)` or `emu.answer(False)`, by tapping a button (`emu.tap_text("Yes")`), or with
`emu.type_text(text)`, which types into the field and presses the confirm key. The full rules are under
[Dialogs](cli.md#dialogs).
