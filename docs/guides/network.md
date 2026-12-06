# Network and fixtures

Fixtures let a test run without the network and give the same answer every time. Record real answers once, keep them in the repository, and replay them.

## Record fixtures

```bash
inkemu run apps/weather --net record --steps "wait 5s"    # once: real requests saved to tests/fixtures/<app_id>/net/
```

## Modes, fixtures and secrets

`ctx.net:request` goes through one of three modes:

- `replay` (default): answers from fixtures; a request without a fixture gets `err='no_fixture'` and a log line
  naming method, URL and `--net record`. Never touches the network.
- `record`: makes the real request and saves it as a fixture.
- `live`: real requests, nothing saved.

`live` and `record` do not use the system CA stores or `HTTP(S)_PROXY`.

Fixtures live in `<fixtures dir>/net/` (default `tests/fixtures/<app_id>/net/`, relative to the working directory),
one `METHOD_host_hash.json` (request key, response status/headers/`body_file`/`delay_ms`) plus a `.body` file.
A request body is matched by its SHA-256 (`request.body_sha256`), whatever the method. A fixture can be written by
hand; a malformed one is ignored with a warning. A fixture written or edited while an `Emu` runs answers its next
request.

`<state root>/secrets.json` (default `.emu/secrets.json`) is a flat `{"name": "value"}` object. Values are replaced by
`{{name}}` in recorded URLs, bodies and headers, and `{{name}}` in app files seeded from the project is replaced
back for `live` and `record` requests, including their percent-encoded forms. A password in the URL
(`https://user:pass@host`) is always recorded as `{{userinfo}}`. Sensitive headers (`authorization`, `cookie`,
`*token*`, `*key*`, ...) are never recorded. Keep `secrets.json` out of git.

`ctx.reader` answers from `<fixtures dir>/reader.json` (see [Supported API](../reference/api.md)). `--fresh` seeds `files/` from `<fixtures dir>/files/` (see [State on disk](../reference/state.md)).

## On the page

- Fixtures: the nearest `tests/fixtures/<app_id>/` up the tree from the app folder (its `net/` and `reader.json`).
  The default is "fixtures, then the network"; the "fixtures only" toggle replays only.
- Network: the page calls servers from the browser, so a server without CORS headers answers `no_network`. Record a
  fixture with `inkemu run --net record` and keep it in the repository.
