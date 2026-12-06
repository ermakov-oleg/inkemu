# In the browser

Open an app in the browser page, use it with the mouse and the keyboard, and share a link to it.

[Open the emulator](https://ermakov-oleg.github.io/inkemu/){ .md-button .md-button--primary }

The same core runs as a static page: **<https://ermakov-oleg.github.io/inkemu/>**. It is for trying an InkApp without
Python or the reader.

## Open an app

An app is a folder with `manifest.json` and `index.lua`. Open an app by pasting a GitHub folder link
(`https://github.com/<owner>/<repo>/tree/<ref>/<path>`), loading a zip, or picking a local folder (re-read it after
editing; "Re-read files" needs a Chromium browser, it uses the File System Access API).

To see one right away, paste the link of the small example app,
[`examples/hello`](https://github.com/ermakov-oleg/inkemu/tree/main/examples/hello):
`https://github.com/ermakov-oleg/inkemu/tree/main/examples/hello`.

## Controls

Click = tap, drag = swipe, long press = hold, arrows/Enter/Esc = side buttons. The full list:

| Input | Action |
| --- | --- |
| Click | tap |
| Double click | double tap |
| Drag | swipe |
| Long press | hold |
| Arrows | side buttons |
| Enter | OK |
| Esc | Back |
| `L` | lock |
| `R` | reload |
| `]` | +1 minute |
| `}` | +1 hour |
| `P` | pause |
| `S` | save a PNG |
| `Y` / `N` | answer a confirm |

The app clock stops while the tab is hidden.

## Share a link

A share link names the app in the page address: `?gh=<owner>/<repo>&ref=<ref>&path=<path>`. It always follows the branch, it is never pinned to a commit.

For the example app that is
`https://ermakov-oleg.github.io/inkemu/?gh=ermakov-oleg/inkemu&ref=main&path=examples/hello`.

## Limits, fixtures and fonts

- Limits: 20 MiB and 2000 files per app; GitHub allows 60 API calls per hour per IP without a token, one call per
  open for a plain branch name (2–3 when the branch name contains `/`).
- Fixtures and network: the page replays fixtures from the nearest `tests/fixtures/<app_id>/` and calls servers
  from the browser, so they need CORS headers. See [Network and fixtures](../guides/network.md#on-the-page).
- Fonts: the bundled DejaVu Sans is used. "Fonts..." takes your own `small.bdf`, `medium.bdf` and `large.bdf`; the
  reader's font is not included. See [Reader fonts](../guides/fonts.md).

## Next

To run the same app from Python, write tests for it or let an agent drive it, see
[Python and pytest](python.md).
