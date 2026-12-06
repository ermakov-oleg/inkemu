# Migration

What changes for apps, tests and scripts written for an earlier release. The newest release comes first; [Changelog](changelog.md) has the rest.

## Upgrading to 0.3

### Installing the command

The `inkemu` command is a native binary now, and the `inkemu` Python package is only the library for pytest (`Emu`):

- Install the command as `inkemu-cli`: in an app project `uv add --dev inkemu-cli` next to `inkemu` and run
  `uv run inkemu ...` as before. `uv tool install inkemu-cli`, `cargo install inkemu` and the archives on
  [GitHub Releases](https://github.com/ermakov-oleg/inkemu/releases) put it on your `PATH` instead; see
  [Install](guides/cli.md#install).
- `python -m inkemu` is gone; call `inkemu` (or `uv run inkemu`).
- `inkemu-mcp` is `inkemu mcp` now. In `.mcp.json` and other MCP configs replace `"command": "inkemu-mcp"` with
  `"command": "inkemu", "args": ["mcp"]`, and `uv run inkemu-mcp` with `uv run inkemu mcp`.

### The CLI, daemon and MCP server

The CLI, the command daemon, the MCP server and the window are Rust now and drop the Python quirks of 0.2:

- `POST /cmd` arguments are typed. 0.2 took `"12"`, `12.7` (truncated) and `"1_000"` for an integer and turned any
  value into text; now `x`, `y` and `ms` take JSON integers only, `text` and `path` strings only, and `duration` a
  string or an integer of milliseconds. Errors show the value as JSON (`'tap': x must be an integer, got "a"`).
  Command-line words are unchanged (`inkemu tap 10 20`, `--steps "tap 10 20"`), except that an integer word is a
  sign and digits only: 0.2 also took `1_000` and padded words.
- `args` in `POST /cmd`: 0.2 took every falsy value (`[]`, `""`, `0`, `false`) as no arguments; now only an object or
  `null` is accepted, anything else is a 400 `bad request: args must be an object`.
- Paths: 0.2 printed shot paths, `--out`, `--state` and `--fixtures` normalised like Python's `pathlib`
  (`./out/` → `out`); now they are printed as given. A relative `inkemu shot PATH` is still made absolute against the
  client's working directory.
- Shots: 0.2 refused a path without an extension (`unknown file extension: `); `serve`, `run` and `shot` now write
  PNG whatever the extension.
- `daemon.json`: 0.2 wrote `{"port": 7480, "pid": 1, ...}` and read string ports and pids; now it is compact JSON
  and `port`, `pid` must be positive integers, `app` a string, `window` a bool (default false).
- Long options: 0.2 took unique prefixes (`--fre` for `--fresh`); now only full names work. `inkemu help` is gone,
  `-h`/`--help` stay.
- A missing app directory: 0.2 `run`/`serve` started the app and failed with exit 1 and a Lua error; now they exit 2
  with `inkemu: no such app directory: PATH`.
- A failed client command whose reply has no `error`: 0.2 printed `inkemu: None`, now
  `inkemu: the daemon reported an error`.
- `inkemu window`: 0.2 opened a Tk window with native dialogs, and closing it stopped the daemon; now it is the
  browser page (see [The window](guides/cli.md#the-window)), and a second `inkemu window` for the same app opens it
  again with exit 0 instead of 2. The daemon now answers `GET` with the page instead of 405 and accepts its own page's
  `Origin`. A window daemon's `shot` writes PNG whatever the extension. The Python modules `inkemu.window`,
  `inkemu.daemon`, `inkemu.paths`, `Emu.on_pending` and `Emu.pending_id` are gone, and Tk is no longer needed.
- MCP `emu_start`: refusals said `window=False`, `fresh=True`, `net=None` and `not 'wifi'`; now `window=false`,
  `fresh=true`, `net=null` and `got "wifi"`.

### `ctx.ui`

- `ctx.ui:create` checks `skins` as the contract says (an image object, `edge`/`pad` of 1 to 4 integers 0..255 in CSS
  order that fit the image, `text_color` 0..15, state variants checked against their own image) and returns
  `nil, "invalid_argument"` for a malformed one. 0.2 kept any table.
- An `image` child of a `ui:layout` spec or a container takes only an image object as `source`; a plain table with
  `width` and `height` is `invalid_argument`.
- In a package for API 2.14 or earlier, a `row` or `column` that refuses a child keeps the children before it
  registered (drawn, hit and focusable) and its own `id` taken, as the reader does; 0.2 registered nothing of it.

### Docked input

- `ctx.input:edit` raises a Lua error for an option of the wrong type (`multiline = "yes"`, `kind = 5`, a `rect`
  without `h`, an `on_end` that is not a function), as the contract says; a value of the right type out of range is still
  `nil, "invalid_argument"`. 0.2 returned `invalid_argument` for both. So `ui:handle_event` on such a field raises.
- While a docked edit is open, a pointer that goes down outside its `rect` and above the keyboard, and the `up`,
  `down`, `left` and `right` keys, reach the app; `ok` is the confirm key. 0.2 sent all input to the edit. The edit's
  plate (`emu.shot()`, OK and Cancel) moved into the bottom `keyboard_h` rows.

## Upgrading to 0.2

Apps and tests written for 0.1 meet these changes; [CHANGELOG.md](https://github.com/ermakov-oleg/inkemu/blob/main/CHANGELOG.md)
has the rest of 0.2.

- `g:round_rect`, `g:measure`, `g:measure_text`, `g:fill_pattern` and `g:pattern_rect` are removed because the reader's
  firmware has none of them. Use `g:rect(x, y, w, h, {radius = r})`, `font:measure(text)` (for example
  `ctx.fonts.medium:measure("Hi")`) and `g:pattern`. There is no compatibility mode.
- A `g` kept after its callback returns `nil, "inactive"` instead of drawing into the next frame.
- `clock:now().weekday` counts from Sunday = 0 (0.1: Sunday = 1), and `revision` starts at 1 (0.1: 0).
- `ctx.log:info`, `warn` and `error` raise a Lua error for a non-string argument.
- `ctx.system:act("sleep")` and `act("power_off")` returned `nil, "invalid_argument"` in 0.1. Now both return
  `nil, "inactive"` except in an `on_input` delivering a key or pointer `up`. There, `"sleep"` returns nothing, and
  when that `on_input` returns the app leaves (`on_leave`, its session ends) and the device locks; `"power_off"`
  returns nothing and the app goes on as if the user cancelled (there is no confirmation dialog).
- `hash`, `hex`, `base64` and `url` take at most 1048576 bytes of input, else `nil, "limit_exceeded"`.
  `base64:decode` also takes the `-_` alphabet and unpadded input, `url:decode` of a malformed `%XX` returns
  `nil, "invalid_argument"` (0.1 kept it), and `random:bytes(n)` takes 1 to 1024 (0.1: 0 to 1048576).
- `g:image` of something that is not an image is `nil, "invalid_argument"`, and of a released `ctx.image` or
  `ctx.qr` image or layer `nil, "invalid_handle"`, instead of drawing nothing or failing the frame (a released
  `ctx.package:image` stays drawable). `layer:draw` on a released layer returns
  `nil, "invalid_handle"` instead of raising, and `release()` returns true.
- `polyline` and `polygon` with too few points or an odd array return `nil, "invalid_argument"` instead of drawing
  nothing or failing the frame; more than 128 points return `nil, "limit_exceeded"`.
- `g:pattern` with an unknown `kind` returns `nil, "invalid_argument"`; without `kind` it draws `dot`.
- `ctx.input:edit`: the edit object's text is the method `ed:text()` (the raw `ed.text` field is gone),
  `ed:close()` returns the final text, `on_end` gets `how = "back"` instead of `"cancel"`, bad options return
  `nil, "invalid_argument"`, and a second edit returns `nil, "busy"` instead of replacing the first. `input:text`
  returns `nil, "busy"` while a text input, an edit or a confirm is open, and `dialog:confirm` while an edit is.
- Circles and arcs follow the contract's pixel rules: half a pixel smaller than in 0.1, an arc of whole turns draws
  nothing, and a filled `arc` is a stroke, not a pie slice.
- Polygons and thick lines are drawn as the reader draws them: a filled `polygon` has no outline (0.1 also
  stroked its edges, one pixel more along the lower and right sides), a `line` or `polyline` thicker than 1 has round
  ends instead of square ones, and `polyline` adds no joints of its own. Thick lines of even width along an axis are
  thinner: width 2 covers 1 row instead of 0.1's 2, width 4 covers 3 rows instead of 4 (not verified on the device,
  see "[Differences from the device](reference/differences.md)"). Pixel baselines with these shapes move.
- A centred `g:text_box` line lands where a centred `g:text` at the box centre would: it starts at
  `x + w // 2 - width // 2`, and a middle block at `y + h // 2 - height // 2`. 0.1 rounded `x + (w - width) / 2`
  half to even, so some centred lines move by one pixel.
- `g:text_box` with an `h` below one line height draws nothing and succeeds; 0.1 drew one line. Give it at least
  `font.line_height`. A line that cannot wrap is clipped at the box edge, CJK and Thai text wraps between
  characters, and packages declaring API 2.16 or later get kinsoku.
- `ctx.fonts:size(px)` with `px` outside 8..96 or fractional returns `nil, "invalid_argument"`; 0.1 returned the
  nearest font. Clamp `px` first, or pick `ctx.fonts.small`, `medium` or `large` directly.
- Text metrics changed: the bundled font's ascents are 17/21/26, DejaVu advances are whole pixels and the baseline
  moved, so text shifts and pixel or screenshot baselines of 0.1 no longer match. Regenerate them, and measure
  with `font:measure` instead of assuming widths.
- `g:text`, `g:text_box`, `font:measure` and `font:layout` return `nil, code` for right-to-left text, invalid
  UTF-8 and text over the byte limits (8192 per call, 65536 per frame and per `layout` call). Before, `measure`
  returned a number and the text was drawn or skipped. Check the second result when the text comes from outside.
- `font:measure` and `font:layout` raise `bad argument #1` for anything but a string or a number; 0.1 measured the
  printed form of `nil` or a table. Pass `tostring(v)` or a real string.
- Draw calls after the 1024th command of a frame return `nil, "limit_exceeded"`; 0.1 dropped them
  with only a log warning. Check the result, or draw fewer commands (a layer or one `g:image`).
- `ctx:invalidate(x)` with anything but nothing or `"full"`, and `ctx:defer_full_refresh(ms)` outside 1..60000 or
  fractional, return `nil, "invalid_argument"`, and a refused `invalidate` no longer asks for a frame.
- `ctx.storage` names are `[a-z0-9._-]`, 1 to 64 bytes, not starting or ending with `.`; others return
  `nil, "invalid_argument"` (0.1 took any name up to 255 bytes). A file already in `files/` with another name is not
  loaded. `write` of more than 262144 bytes and every quota overrun return `nil, "limit_exceeded"` (0.1: `no_space`),
  and `remove` of an absent file returns true.
- `ctx.files` follows the contract: names of 1 to 128 bytes without `/ \ : * ? " < > | ~`, a leading `.` or device names
  (a space inside is legal now); names differing only in case are one file; `list()` returns `{name, size}` items,
  not bare names; `read(name, offset, len)` returns at most `len` bytes (default and largest 65536) instead of the
  whole file; the folder has no byte quota, and a 513th file is `limit_exceeded`. A `write` or `append` of more than
  262144 bytes and every quota overrun return `nil, "limit_exceeded"` (0.1: `no_space`), `remove` of an absent file
  returns true, and `append` checks the name like `write`.
- `--fresh` seeding skips fixture files whose names `ctx.storage` would refuse (uppercase, braces).
- `ctx.net:request` answers follow the contract: the 0.1 fields `code` and `error` are gone (read `status` and `err`), a
  complete answer has `ok = true` with any status, and an answer without a response (`no_fixture`, `no_network`,
  `timeout`) has `ok = false` and no `status` or `body` (0.1: `status = 0`). A body over 131072 bytes is cut there
  with `err = "limit_exceeded"`; `bytes` stays the full size.
- `request` takes one request at a time: another one before the answer returns `nil, "busy"`, so start the next one
  in the callback (or with `ctx:after`). The method must be one of the 13 the contract lists, uppercase (0.1 upper-cased `post`
  and never answered others). Bad options return `nil, "invalid_argument"` instead of starting a request: a missing
  or non-string `url` (0.1 raised), a `body` on `GET` or `HEAD`, `timeout_ms` outside 1000..60000 or fractional,
  more than 16 headers, a header name over 64 bytes, headers over 65536 bytes in all, CR, LF or NUL in a header
  (0.1 dropped a header value that was not a string or number; now the call fails). A `url` over 1024 bytes or a
  `body` over 65536 bytes returns `nil, "limit_exceeded"`.
- Fixtures key on the body of every method that sends one, not only `POST`: a `PUT`, `PATCH`, `REPORT`, ... fixture
  needs the body's `body_sha256`. Such fixtures with a `null` hash (recorded by early 0.2 builds, since 0.1 never
  answered those methods, or written by hand) no longer match; record them again or add the hash. `GET` and `POST`
  fixtures stay valid.
- A request body without a `content-type` header goes out as `text/plain; charset=utf-8`, as the contract says. 0.1's native
  `live` and `record` sent `application/x-www-form-urlencoded`, so a server that relied on that now needs an
  explicit `content-type` header from the app.
- `ctx.net:keep_wifi(ms)` returns nothing (0.1: one nil) and returns `nil, "invalid_argument"` for a number that is
  not an integer from -1 to 2147483647.
- Lock screen: the first session's `ctx.lock.reason` is `"first"` (0.1: `"lock"`); wakes are aligned to
  whole multiples of `interval_sec` in local time, so the first one may come sooner than `interval_sec` after
  locking (0.1: every `interval_sec` from the lock); `interval_sec` defaults to 60 and is clamped to 30..3600 (0.1:
  no block value, no wakes); a networked session stops waiting 28 s after it started and cancels what is left
  (0.1: a timer wake waited 30 s and still delivered late answers); `ctx:after` in a lock screen without
  `"net": true` and `ctx:set_tick` in any lock session do nothing (0.1 ran them); `net_interval_sec` makes later
  wakes run without `ctx.net`; a networked first session draws twice. `set_interval` takes only an integer 30..3600
  and returns nothing (0.1: any positive number, `true`), `lock:done()` returns nothing, and `budget:extend`,
  `input:text`, `input:edit`, `dialog:confirm`, `dialog:toast` and `screen:set_orientation` return
  `nil, "inactive"` in a lock session.
  `ctx.lock.elapsed_sec` counts from the previous lock-screen present (0.1: from the start of the previous cycle).
- `g:image{gray = true}` makes the frame a gray frame (0.1 ignored it), and `emu.shot()` returns a mode `"L"` image
  for it instead of mode `"1"`. Code that reads pixels as 0 or 255 keeps working on the black and white parts; use
  `emu.raw_frame()` if you need a 1-bit image (Pillow's `.convert("1")` dithers; for the same threshold use
  `.point(lambda v: 0 if v < 128 else 255, "1")`).
