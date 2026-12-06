# Supported API

What the emulated firmware API 2.33 offers an app, as inkemu implements it. Where inkemu departs from the device, see [Differences from the device](differences.md).

inkemu emulates firmware API 2.33, build 26112001 (`ctx.device.firmware` is `XT Licorice 26112001`, `model`
`x4_pro`, `name` `book`), as inventoried on a reader. A manifest asking for a higher `api` is refused. `Emu(firmware_api=...)` only affects that manifest check and
`ctx.api`; the API surface is always 2.33.

## Callbacks and lifecycle

Callbacks: `on_load`, `on_resume`, `on_draw(ctx, g)`, `on_input(ctx, ev)` (pointer taps, double taps, swipes and
holds; side-button keys), `on_tick`, `on_leave`. A `lockscreen` block in the manifest runs its own entry file as
in §15: one short session on lock (`ctx.lock.reason` is `"first"`) and one on every wake (`"timer"`). Wakes come at
the next whole multiple of `interval_sec` in local time (60 wakes on the minute); `interval_sec` defaults to 60 and,
like `net_interval_sec`, is clamped to 30..3600. `ctx.lock` has `reason`, `elapsed_sec` (since the previous
lock-screen present), `interval_sec`, `net`, `set_interval` (an integer 30..3600 for the sleeps after this session,
else `nil, "invalid_argument"`) and `done`. A session runs `on_load`, then `on_draw`, and ends: `ctx:set_tick`
does nothing, `ctx:after` does nothing unless the block declares `net`, and `budget:extend`, `input:text`,
`input:edit`, `dialog:confirm`, `dialog:toast` and `screen:set_orientation` return `nil, "inactive"`. With
`"net": true`, `ctx.lock.net` (and `ctx.net`) is there in the first session and then only once `net_interval_sec`
(default `interval_sec`) has passed since the last session that had it. A networked session with requests or timers
left after `on_load` waits in the preparation phase until they are done, `ctx.lock:done()`, or 28 s after the session
started; then what is left is cancelled and never delivers, and `on_draw` runs. A `first` session draws the stored
data at once before waiting, so it presents two frames; a `ctx:invalidate()` while waiting draws nothing extra.

## Drawing

Drawing (`g`): `size`, `clear`, `rect`, `line`, `circle`, `arc`, `polyline`, `polygon`, `pattern`, `text`,
`text_box` and `image`, plus layers via `ctx.layers`. A `g` works only during its callback (`on_draw` or
`layer:draw`); after it returns, every method returns `nil, "inactive"`. A frame accepts 1024 commands, and each
line a `text_box` draws is one of them. A call past the cap returns `nil, "limit_exceeded"` and draws nothing (a
`text_box` that does not fit whole is refused whole); the frame logs one warning with the number of commands asked
for.

## Shapes and images

Shapes and images, as in the contract (§6):

- `polyline` takes 2 to 128 points and `polygon` 3 to 128, as a flat `{x1, y1, x2, y2, ...}` array (inkemu also
  takes 0.1's `{x, y}` and `{x = , y = }` points). Fewer points or an odd array is `nil, "invalid_argument"`; more
  than 128 points is `nil, "limit_exceeded"`, as on the reader (deviation D2; the contract says `invalid_argument`).
- `polygon` fills the pixels whose centre is inside it by the even-odd rule, closed from the last point to the
  first, with no outline; without `fill` it is the closed `polyline`. As measured on firmware 26112001, a point
  `(x, y)` stands for the centre of pixel `(x, y)`, as the ends of a `line` do (deviation D16).
- `line` with `line_width` above 1 covers the pixels whose centre is closer than `line_width / 2` to the segment
  between the centres of its end pixels, so its ends are round (firmware 26112001). `polyline` is one `line` per
  pair of adjacent points, overlaps drawn once.
- `circle` fills the pixels whose centre is closer than `r` to `(cx + 0.5, cy + 0.5)`; its stroke is the ring of
  those at `r - line_width` or more. `arc` is that stroke from `start_deg` clockwise to `end_deg` (`fill` does not
  apply); when the two differ by a whole multiple of 360 nothing is drawn, and any other span over 360 degrees draws
  only its remainder modulo 360 (from 0 to 370 is the arc from 0 to 10).
- `g:pattern`: `kind` defaults to `dot` and `density` to 50. An unknown `kind`, or a `density` that is not a whole
  number from 0 to 100, is `nil, "invalid_argument"` and draws nothing.
- `g:image(img, x, y, opts)` takes an object from `ctx.package:image`, `ctx.image`, `ctx.qr` or `ctx.layers`.
  Anything else, or a layer drawn into itself, is `nil, "invalid_argument"`; a released runtime image or layer is
  `nil, "invalid_handle"`. `src = {x = , y = , w = , h = }`, or `{x, y, w, h}` by position, draws only that region of
  the image: four whole numbers, `x, y >= 0`, `w, h >= 1`, inside the image, else `nil, "invalid_argument"`; `w` and
  `h` then scale the region. `invert = true` swaps black and white after dithering, `radius` clips the output to
  the corners `g:rect{radius}` draws, and a `color` of 0–7 draws the ink of a black-and-white image white.
- `release()` of an image or a layer returns true and can be repeated. A `ctx.package:image` stays drawable after it
  (§8); an image from `ctx.image` or `ctx.qr`, or a layer, is then `nil, "invalid_handle"`. `layer:draw` on a
  released layer returns `nil, "invalid_handle"` without calling the function.

## Text

Text, as in the contract (§7):

- `g:text`, `g:text_box` and `font:measure` take up to 8192 bytes per call, `font:layout` up to 65536, and all text
  of one frame up to 65536 bytes; past that the call returns `nil, "limit_exceeded"`. Text that is not valid UTF-8
  is `nil, "invalid_argument"`, and so is text with a right-to-left character; `g:text` and `g:text_box` also log a
  warning.
- A tab is one space; `\n` and other control characters have no width and are not drawn (`text_box` breaks the line
  at `\n`).
- `font:measure(text, {bold, tabular})`: bold adds 1 pixel to a line that has any width; with `tabular` every digit
  takes the width of the widest digit. `italic`, `underline` and `strike` do not change it.
- `g:text_box(x, y, w, h, text, opts)` takes `wrap` (`"word"`, `"char"`, `"none"`), `overflow` (`"clip"`,
  `"ellipsis"`, `"visible"`), `line_gap`, `bold`, `tabular`, `italic`, `underline` and `strike`. `word` breaks at
  spaces and beside CJK and Thai characters and splits a word wider than the box at a code point; whitespace at
  either end of a line takes no width; combining marks and Thai vowels stay with their character; a bold line wraps
  at `w - 1`; from API 2.16 the line-start and line-end punctuation rules move a break back. `clip` keeps the lines
  that fit whole (none is fine: nothing is drawn, the call succeeds) and cuts a line that cannot wrap at the box
  edge; `ellipsis` ends the last line that fits with `…` (`...` in a font without one); `visible` keeps every line.
  A centred line starts at `x + w // 2 - width // 2` and a middle block at `y + h // 2 - height // 2`, where a
  centred `g:text` at the box centre lands (§7: `x - width // 2`, `y - line_height // 2`).
- `font:layout(text, w, h, opts)` returns `lines, height, consumed`, three integers, by the same rules: `height` is
  `n * line_height + (n - 1) * line_gap` and `consumed` the bytes taken, on a code-point boundary, with the newline
  or the space at the page's end. `lines` is the number of commands the same `text_box` costs.
- `underline` and `strike` draw a line of `max(1, (line_height + 12) // 24)` pixels under or through each line, as
  long as its `measure` width; each is one more command. `italic` slants the glyphs about 18 %. `valign =
  "baseline"` puts `y` on the baseline.
- `bold` and `tabular` work for packages that declare API 2.16 or above, `italic`, `underline` and `strike` for 2.28
  or above; older packages get the plain text.
- `ctx.fonts:size(px, sample)`: `px` is a whole number from 8 to 96 and `sample` nil or text (at most 256 bytes,
  valid UTF-8, no NUL, no right-to-left text), else `nil, "invalid_argument"`; a `sample` that is neither a string
  nor nil (a number included) raises an error. The answer is still the nearest of the three system fonts.

## Frames and refresh

Frames: `emu.status()["refresh"]` is the waveform of the last app frame presented, `"partial"`, `"full"` or
`"gray"`, and `emu.status()["refreshes"]` lists the waveforms of the last 64 app frames, oldest first (one step such
as a tap can present more than one frame). The rules, as in the contract:

- `ctx:invalidate()` asks for a partial frame and `ctx:invalidate("full")` or `ctx.system:act("refresh")` for a full
  one; one full request among several makes the frame full. A request made in `on_draw` is for the next frame.
- After 29 partial frames the 30th is full (the firmware's default setting; inkemu does not let you change it). Any
  full frame starts the count again.
- `ctx:defer_full_refresh(ms)` holds that automatic full back for `ms` of virtual time; the first frame after the
  deadline gets the full it is owed, and at 60 partial frames the frame is full even while deferred.
- The first frame of every app session (start, restart, reload, unlock) is full; the contract leaves it open, this is
  inkemu's choice. Lock screen frames count like app frames: the first lock session is full, a timer wake partial
  (full after `ctx:invalidate("full")`, also from its `on_draw`), the second frame of a networked first session
  partial, and the partial count goes on across wakes (§15).
- The error overlay, dialogs and toasts are not frames of the app, and a frame whose `on_draw` fails is not counted.
- A gray frame (below) is `"gray"`: a full refresh with the grayscale waveform, whatever `invalidate` asked for. The
  next normal frame is full and the one after it partial again.

## Gray frames

Gray frames (§3): a frame in which a `g:image` call sets `gray = true` is drawn in `ctx.screen.gray_still` = 4 ink
steps. Every colour becomes `(color * 4) // 16` steps (3, 4, 8, 12, 15 give 0, 1, 2, 3, 3) for `clear`, rectangles,
lines, text, patterns and images alike; a black-and-white image or layer keeps its two levels (ink dots in `color`),
and a grey image takes the step of each pixel's own grey. `gray` inside `layer:draw` has no effect (layers are black
and white). `emu.shot()` returns a Pillow image of mode `"L"` for a gray frame, with 255, 170, 85 and 0 for 0 to 3
steps, and mode `"1"` for every other frame; `emu.raw_frame()` stays mode `"1"`, the steps' threshold (2 and 3 are
ink), also while the frame is covered. The page shows the frame in gray. While the error overlay, a dialog or a toast
covers the app, a gray frame is drawn as a normal one and presented as `"full"`.

## Grey

Grey, as measured on 26112001: the canvas of a normal frame is 1-bit, and grey is a pattern of black and white pixels.

- `color` is a threshold on the device's scale of 0 (paper) to 15 (ink): 0–7 draw white and 8–15 black in `rect`,
  `circle`, `arc`, `line`, `polygon`, `polyline`, `text` and `text_box`. Without `color` they draw black.
- `g:pattern(x, y, w, h, {kind, density, color})` sets the pattern's pixels to `color` and leaves the others as they
  are, so `color = 0` puts white dots over ink. `kind = 'dot'` is an ordered dither, the standard 8×8 Bayer matrix
  anchored to the screen, with `density` percent of ink. `'line'` inks every other row and `'cross'` is a grid with a
  3 px pitch (about 57 %). Any other kind is `nil, "invalid_argument"` and draws nothing, as on the device.
- `g:rect(x, y, w, h, {radius = r})` rounds the corners; this is how the firmware's own UI draws rounded boxes.
- A grey PNG or JPEG from `ctx.image` is dithered by `g:image` after scaling (in a gray frame it keeps 4 steps).

## `ctx`

`ctx`:

- `invalidate` (nothing or `"full"`; another argument is `nil, "invalid_argument"`), `after`/timers, `set_tick`,
  `defer_full_refresh` (whole ms from 1 to 60000, else `nil, "invalid_argument"`), `quit`, `save_state`, `state`,
  `api`.
- `log`: a table with `error`, `info` and `warn`, each logging with its level (`[app] WARN ...`).
- `capabilities`, `clock` (`now`, `millis`), `device` (`battery`, `firmware`, `model`, `name`, `id_for_app`,
  `lock_timer`), `fonts`.
- `storage` (`read`, `write`, `exists`, `size`, `remove`, `list`, `usage` = `{bytes, files, max_bytes, max_files}`;
  names `[a-z0-9._-]` up to 64 bytes; 262144 bytes per `write`, 512 files, 128 MiB in all, over that is
  `limit_exceeded`; `remove` of an absent file is true).
- `files` (`read(name, offset, len)`, `write`, `append`, `exists`, `size`, `remove`, `list` = `{name, size}` items;
  `path` = `/AppFiles/<app_id>`; names as §29, case-insensitive with the creation spelling kept; 262144 bytes per
  call, 512 files, no total limit).
- `package` (`read`, `open_text`, `image`, `exists`, `size`, `cache_stats` = `{}`).
- `net`: `request` with the 13 methods of §14 (a `HEAD` answer has `body = ""` and `bytes = 0`), one at a time,
  and `save = {to = "files" | "storage", name}` (a 2xx body replaces the file before the callback, up to 8388608
  bytes in the app folder and 262144 in storage, within their quotas); `keep_wifi` checks its argument and only
  logs. `dialog` (`confirm`, `toast`), `input` (`text`, `edit`, `keyboard_h` = 436,
  `pointer` = true). `input:edit` checks its options as §4 (`rect`, `text`, `placeholder`, `max_chars`, `kind`,
  `multiline`, `enter`, else `nil, "invalid_argument"`) and returns `ed` with `set_text`, `text` and `close`;
  `on_end` gets `how` = `"enter"` or `"back"` (the Back key or `answer no`). While it is open, another `edit`,
  `input:text` and `dialog:confirm` return `nil, "busy"`; `edit` and `input:text` are also busy while a text input
  or a confirm is open.
- `image`, `qr`, `json`, `base64` (`encode` with `{url = true}`, `decode`), `hex`, `url` (`encode`, `decode`, `query`), `zlib`, `random` (`uuid`, `bytes` of 1 to 1024).
- `hash`: `sha256`, `md5` and `hmac_sha256` return the raw digest bytes (use `ctx.hex:encode` for text); `sha1` returns the
  20 raw bytes too; `crc32` returns a signed 32-bit integer (values from 2^31 wrap to negative); all verified in QEMU on firmware 26112001.
- `screen` (`width`, `height`, `orientation`, `set_orientation`, `gray_levels` = 2, `gray_still` = 4),
  `frontlight` (`get`, `set`, `reset`), `system` (`can_open`, `open`, `act`: `refresh`, `sleep`), `i18n`
  (`locale`), `perf` (`info` = `{tick_us, draw_us, cmd_count, image_count, asset_hit, asset_miss, draw_frame}`:
  `cmd_count` and `image_count` are the commands and `g:image` calls accepted in the last frame, `draw_frame` the
  frames of this session), `gc`, `budget`, `reader` (answers from `<fixtures dir>/reader.json`), `lockscreen`, `lock`.
- `ui` (§16): see [`ctx.ui`](#ctxui) below.

## `clock:now()`

`clock:now()` has `year month day hour minute second weekday hour12 date_order date_sep epoch_sec local_sec
offset_minutes revision valid`.

## `ctx.ui`

`ctx.ui` (§16) is the reader's control library written again in Lua from the contract and from black-box
measurements of firmware 26112001. It runs in the app's Lua state in an environment of its own, and its
instructions count against the app's budget. `ctx.capabilities.ui` is true without `"requires": ["ui"]`, and the
package manifest's `api` decides which rules apply.

- Every method and control kind of §16 works: `create` (with `skins` and `focus_style`), `begin_frame`/`end_frame`,
  `label`, `button` (text, image buttons, `selected`, `emphasis`, `badge`, `border`, `align`, skins, both focus
  styles), `switch`, `image`, `region` with its `draw`, `field` with editing through `ctx.input:edit`
  (`enter = "next"`, `ui:editing`, `ui:stop_edit`), the composite controls `tabs` (with `selected_style`), `radio`,
  `stepper`, `pager`, `list` (with page turning by the arrow keys) and `progress` (solid and stripes), `ui:skin`
  (nine-slice and the derived looks), `handle_event`, `focus`/`focused` with parts, the arrow keys (by position from
  API 2.13, in declaration order before it), `row`/`column` (the 2.15 flex layout; the earlier rules for packages
  before 2.15), `grid`, `stack` and `ui:layout`.
- A `field` edits with inkemu's docked input, which is a dialog plate (see
  [Differences from the device](differences.md)).
- Where the reader measurably differs from the contract, inkemu follows the reader; [`spec/deviations.md`](deviations.md) lists
  each case.
- The recorded firmware outputs are replayed in [`tests/test_inkui_oracle.py`](https://github.com/ermakov-oleg/inkemu/blob/main/tests/test_inkui_oracle.py). A "Today" app built on `ctx.ui`
  draws its main, clock-face and setup screens in inkemu pixel for pixel as in x4pro-emu, except where the app
  draws its own shapes; its `ui:layout` boxes, focus and event results matched exactly. That comparison was a local
  run with the reader's BDF fonts, which are not in this repository, so it cannot be reproduced from it.
