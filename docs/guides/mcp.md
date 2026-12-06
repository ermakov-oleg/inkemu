# MCP for agents

Connect an AI agent to inkemu, so it can run your app and check what it draws while it works on the code.

`inkemu mcp` is a stdio MCP server, so an agent can start the app, tap, wait and look at screenshots. It comes with
the `inkemu` command; [Install](cli.md#install) has the ways to get it.

## Add it to your agent

In Claude Code, from your app project:

```bash
claude mcp add --scope project inkemu -- uv run inkemu mcp   # inkemu-cli is a dev dependency; writes .mcp.json
claude mcp add inkemu -- inkemu mcp                          # inkemu is on your PATH
```

Other clients take the same command, e.g. `{"mcpServers": {"inkemu": {"command": "inkemu", "args": ["mcp"]}}}`, or
`"command": "uv", "args": ["run", "inkemu", "mcp"]` for the project's pinned version. App paths are relative to the
server's working directory, which is the project for Claude Code.

## Tools

`emu_start(app, window=None, net=None, fresh=False, port=0)` starts a detached daemon, headless and `replay` unless
asked otherwise, or reuses the running one for the same app; it refuses with `ok: false` when that daemon runs in
another `window`/`net` mode or `fresh=True` is asked, so call `emu_stop` first.

The other tools work on that daemon:

- Input: `emu_tap`, `emu_tap_text`, `emu_double_tap`, `emu_swipe`, `emu_hold`, `emu_key`, `emu_type`, `emu_answer`.
- Time: `emu_wait` (advance virtual time, e.g. `'61s'`), `emu_resume` (let the clock run again after remote commands
  froze it).
- App and device: `emu_lock`, `emu_unlock`, `emu_reload` (reload the app code, keeping its state), `emu_restart`
  (restart the app from scratch), `emu_stop` (stop the daemon; an open page shows it stopped).
- Looking: `emu_screenshot` (PNG image), `emu_texts` (visible texts with coordinates, plus errors, warnings and
  status), `emu_log` (the full emulator log).

The daemon listens on 127.0.0.1 only and rejects requests with a foreign `Host`, an `Origin` other than its own
page's, or a POST that is not JSON.

Headless, it is the daemon `inkemu serve` runs (with `window=True`, the one of `inkemu window`, which also opens the page in the browser); the commands and protocol are in [CLI and daemon](cli.md).
