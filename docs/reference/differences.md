# Differences from the device

This page lists where the reader differs from the official contract, what inkemu does not emulate and what is not
verified on the device.

## Where the reader differs from the contract

inkemu follows the official InkApp API contract 2.33.2. Where the reader (firmware 26112001) was seen to do something
else, inkemu does what the reader does:

- `ctx.input.keyboard_h` is 436, not the 340 the contract lists for the X4 Pro.
- `polyline` and `polygon` with more than 128 points return `nil, "limit_exceeded"`, not `invalid_argument`. Too few
  points or an odd array is still `invalid_argument`.
- A filled `polygon` draws no outline.
- `ctx.ui`:
  - an `emphasis` button is drawn filled for every package; the contract draws it with a 3 px stroke before API 2.14;
  - `ui:handle_event` with a key of phase `repeat` returns `nil, "invalid_argument"`;
  - `ok` activates the focused control only on an `up` that follows an `ok` `down` with focus unchanged since; an `up`
    without its `down`, or a second `up`, returns `nil, nil`;
  - a `tap`, `double_tap` or `hold` acts on the control under the press point (`down_x`, `down_y`), not where the
    event ended;
  - before API 2.13, an arrow key at the first or last control returns that control's id with focus there, not
    `nil, nil`;
  - before API 2.15, a `row` or `column` does not clip its children: a child larger than its container is drawn whole;
  - from API 2.16, the fit width of a `switch` and of `tabs` is measured in bold, as the 2.16 defaults draw them
    (unless `bold = false`);
  - from API 2.16, `reserve` widens a `label` or `button` wherever its width comes from its content, not only with
    `w = "fit"`;
  - in a frame, a `row` or `column` that refuses a child (`invalid_argument`) or runs past the 128 controls of a frame
    (`limit_exceeded`) keeps the container and the children before it: they are drawn, hit and take focus. The
    contract draws nothing of it. From API 2.15 the sizing fields of the whole tree are checked first, so a bad
    sizing field refuses the call before anything is drawn.

## Not emulated or not verified

- Without BDF files (see [Reader fonts](../guides/fonts.md)) text is DejaVu Sans, so text widths differ from the device (line heights and
  ascents are the device's); `ctx.fonts:size(px)` picks the nearest of the three; an app cannot bring its own font.
- Text rules not emulated: `align = "justify"` draws as `left`; a character DejaVu Sans lacks draws nothing
  (the device draws a box; BDF files use their `DEFAULT_CHAR`); `small` does not switch to `medium` for CJK; the
  line-break rules know CJK, Thai and Tibetan by code point ranges, not by Unicode's line-breaking classes.
- Lua is 5.5 with 32-bit integers and 32-bit floats, like the device (`math.maxinteger` is 2147483647,
  `16777217.0 == 16777216.0`).
- The app sees no `io`, `os`, `debug`, `package`, `load`, `loadstring`, `dofile`, `loadfile`, `collectgarbage` or
  `print`, as on the device; `require` searches only the app folder. Lua 5.5's global `warn` is visible to the app.
- Not emulated, so nil: `ctx.crypto`, `ctx.nn`, `ctx.widget`, `dialog:choose`, `i18n:t`,
  `input.keys`, `input.listen`, `input.gamepad`, `device.display`, `device.keep_awake`, `device.radios`,
  `screen.occlusion`. No BLE, no WebSocket.
- `ctx.capabilities` reports what inkemu emulates, except that `image_transform` is true as on the device: `dialog frontlight image_decode image_transform pattern reader ui`
  are true, `ble identity nn ttf` false. The device reports `ble dialog frontlight identity image_decode
  image_transform nn pattern reader ui` as true and `ttf` as false. Neither has `shake` (2.33.2): shake to turn pages
  is an X4 Classic capability, so `ctx.device.shake` is nil, as on the X4 Pro. inkemu does not emulate the X4 Classic.
- The manifest's `requires` is not checked: an app listing a capability inkemu lacks or does not know still starts.
- Docked input (`ctx.input:edit`) is a dialog plate in the bottom `keyboard_h` rows, where the keyboard is. Input
  is routed as the contract says: a pointer belongs to the side where it went down, so one going down above the keyboard and
  outside `rect` reaches the app (`ctx.ui` fields switch and buttons work during an edit), one in `rect` or
  anywhere in the bottom `keyboard_h` rows does not, even where the app's picture shows below the plate (a tap on
  OK or Cancel answers the edit); Back ends the edit, `ok` is the confirm key, and the other keys reach the app.
  The host draws no text in `rect` (it is checked and logged), `kind` and `placeholder` are only checked, and there
  is no cursor, composition or full-screen fallback. The page adds a text field under the screen whose submitted
  text replaces the edit's; taps and keys outside it are routed as above. `type` types the text and presses the
  confirm key; a newline in it is the confirm
  key too. With `enter = "newline"`, `type` and `answer yes` insert a line break and the field stays open.
- `ctx.system:act(s)` needs a string ("string expected" otherwise), as on the device; an unknown name returns
  `nil, "invalid_argument"`. `"refresh"` makes the next frame full, like `ctx:invalidate("full")`. `"sleep"` and
  `"power_off"` work only in an `on_input` delivering a key or pointer `up`, elsewhere (and in a lock screen
  session) they return `nil, "inactive"`. `"sleep"` returns nothing; when that `on_input` returns, the app leaves
  (`on_leave`) and the device locks as with `emu.lock()`, unless the callback failed or called `ctx:quit()`.
  `"power_off"` is not emulated: there is no confirmation dialog (so no `on_pause`/`on_resume` and never `busy`),
  the call returns nothing, logs it and the app goes on as if the user cancelled.
- Lock screen: the battery and Wi-Fi rules of `ctx.lock.net` (below 20%, three failed connections) and the radios
  being off in timer wakes are not emulated; a script error shows the error overlay instead of the system's default
  lock-screen picture (wakes stop, as on the device); `lockscreen.net` without the `net` permission is not refused;
  callback time limits (2000 ms for a session, 1500 ms for the final `on_draw`) are not measured.
- Gray frames: `ctx.image:decode{gray = true}` and the dot patterns of 4-level images in normal frames are not
  emulated.
- Not verified on the device:
  - gray frames as a whole; inkemu follows the contract;
  - a toast over a gray frame: the contract names a system input method, dialog or similar screen; inkemu treats a
    toast as one too, so the frame is drawn as a normal one;
  - the 2.26 call form `ctx:log(...)`, which still logs;
  - the lock screen as a whole, which inkemu takes from the contract; in particular `set_interval`'s code for a bad
    value (inkemu: `invalid_argument`; the contract gives only the range), `ctx.lock:done()` from `on_load` (inkemu:
    the session draws at once), and the timer object `ctx:after` returns where it does nothing (inkemu: one with a
    `cancel` that does nothing);
  - `ctx.perf:info()`'s `tick_us`, `draw_us`, `asset_hit` and `asset_miss`, which measure the device's renderer:
    always 0 in inkemu;
  - the format of the level prefix of `ctx.log:info/warn/error`;
  - the meaning of `clock:now().revision` (inkemu: it changes when the clock is moved by a wait, `]` or `}`, not
    when time passes in the window or with an input);
  - the result format of `ctx.hash:hmac_sha256` (raw bytes in inkemu);
  - the level `ctx.frontlight:reset()` goes back to (inkemu: the level at start, 0);
  - `url:query` with more than 64 items (inkemu: `nil, "limit_exceeded"`; the contract names no code);
  - completion of `PUT`, `PATCH`, `DELETE` and the other methods after `GET` and `POST` (inkemu answers them as the
    contract says);
  - the code for a `url` over 1024 bytes or a `body` over 65536 bytes (inkemu: `limit_exceeded`; the contract names
    none), and for a `save` table without `to` or `name` (inkemu: `invalid_argument`);
  - a number as a header value (inkemu sends it as text; the contract says strings);
  - the default `content-type`: the contract names one for every method except `GET` and `HEAD`, and inkemu sets the header only when
    a body is sent, because a request without a body needs no `content-type`;
  - whether `density` changes the `line` and `cross` patterns (inkemu: no); whether `line` and `cross` are anchored
    to the screen like `dot` or to the box (inkemu: the screen);
  - `g:pattern` with a `density` that is not a number (inkemu: the frame fails with "g: bad values in on_draw");
  - a thick `line` of even `line_width` along an axis: inkemu takes the contract's rule literally, so a horizontal
    line of width 2 is one pixel tall (only slanted lines of widths 2 and 3 were compared with the firmware);
  - the colour threshold in `arc`, `polyline` and `text_box` (it was compared with the firmware for `rect`,
    `circle`, `line` and text);
  - `color` outside 0–15: inkemu applies the same threshold (below 8 is white);
  - `g:clear(color)` in a normal frame, which keeps the 0.1 rule (0 white, any other number black, not the 8–15
    threshold); in a gray frame it clears to the colour's step like the other calls;
  - the `fill` option of shapes, which inkemu takes as false for 0, `""` and `{}`, unlike Lua;
  - text options the contract leaves open: `line_gap` outside 0–255 (inkemu clamps it), an unknown `wrap` or
    `overflow` (inkemu: the default), a newline at the very end of the text (inkemu: no empty line after it),
    `consumed` when `ellipsis` took characters off the last line (inkemu: the bytes up to the kept ones), a
    `text_box` with no line that fits in a frame that is already full (inkemu: accepted, it costs nothing), a
    `ctx.fonts:size` sample over 256 bytes (inkemu: `invalid_argument`).
- `g:image` resolves the image when the command is recorded, not at the end of `on_draw`.
- Images and layers have no transparency: a new layer is white, not transparent, so a layer covers what lies under
  it and `invert` turns its undrawn area black. `g:image`'s `background` is not emulated (with opaque images there is
  nothing for it to show through), nor are the transforms (`flip_x`, `flip_y`, `rotate`, `pivot_x`,
  `pivot_y`): `ctx.capabilities.image_transform` is true as on the device, but these options are ignored and the
  log warns once per session. `w` and `h` scale
  each side on its own, up to 8192 (the contract scales only when both are set, up to 4096), and shrinking the width
  is Lanczos plus dithering, not nearest-neighbour. `color` tints only an image (or `src` region) whose pixels are
  all pure black or white, so an anti-aliased PNG icon is not tinted.
- `job:cancel()` frees the request slot at once; on the device the cancelled request holds it until the abort
  finishes, and `request` returns `nil, "busy"` meanwhile. After a cancel, retry from `ctx:after` or the next
  callback, not straight away.
- Layers: `draw` inside `on_draw` or inside another `draw` still runs (the contract returns `nil, "busy"`), an error
  in its function fails the app, and `set_bits` and the limit of 4 layers are not emulated.
- Remote commands (daemon verbs, MCP) freeze the window clock, read-only ones included, so a screenshot is stable;
  `resume`, or `P` on the page, lets time run again.
- A callback (or the lock screen) that runs more than 200 million Lua instructions is aborted as an app error
  ("callback exceeded the instruction budget ... - infinite loop?"); the device has its own, unknown budget.
  Time spent inside C functions such as `string.rep` or pattern matching is not counted.
- Lua `__gc` finalizers run outside the instruction budget, so a finalizer that loops forever hangs the emulator.
