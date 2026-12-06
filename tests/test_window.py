"""`inkemu window` black-box: HTTP exactly as the page speaks it, processes and files."""

import contextlib
import http.client
import json
import signal
import time
from collections.abc import Callable
from datetime import datetime, timedelta
from pathlib import Path
from urllib.parse import urlencode

import pytest

HELLO = Path(__file__).resolve().parent.parent / "examples" / "hello"
OK = {"ok": True, "error": None}
SAME_ORIGIN = object()


def request(port, method, path, body=None, *, host=None, origin=SAME_ORIGIN):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    try:
        c.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
        c.putheader("Host", host or f"127.0.0.1:{port}")
        if origin is SAME_ORIGIN:
            origin = f"http://127.0.0.1:{port}"
        if origin is not None:
            c.putheader("Origin", origin)
        data = b""
        if body is not None:
            data = json.dumps(body).encode()
            c.putheader("Content-Type", "application/json")
            c.putheader("Content-Length", str(len(data)))
        c.endheaders(data)
        r = c.getresponse()
        return r.status, r.headers, r.read()
    finally:
        c.close()


def page(port, cmd, **args) -> dict:
    status, _, body = request(port, "POST", "/cmd", {"page": True, "cmd": cmd, "args": args})
    assert status == 200, body
    return json.loads(body)


def poll(port, **query) -> dict:
    status, _, body = request(port, "GET", "/poll?" + urlencode({k: v for k, v in query.items() if v is not None}))
    assert status == 200, body
    return json.loads(body)


def poll_until(port, pred: Callable[[dict], bool], *, frame=None, timeout: float = 10) -> dict:
    """Polls until `pred` holds: the first poll answers at once, the next ones wait for a new version."""
    deadline = time.monotonic() + timeout
    snap = poll(port, frame=frame)
    while not pred(snap):
        assert time.monotonic() < deadline, f"no matching snapshot within {timeout} s: {snap['status']}"
        snap = poll(port, since=snap["version"], frame=frame)
    return snap


def when(snap) -> datetime:
    return datetime.fromisoformat(snap["status"]["time"])


def shows(snap, text) -> bool:
    return any(t["text"] == text for t in snap["texts"])


@pytest.fixture
def window(start_serve):
    return start_serve(HELLO, verb="window")


def test_page_files_and_foreign_requests(window):
    port = window.port
    status, headers, body = request(port, "GET", "/")
    assert status == 200 and b'<html lang="en" data-backend="daemon">' in body
    assert headers["Cache-Control"] == "no-store"
    assert headers["Content-Security-Policy"] == "frame-ancestors 'none'"
    status, headers, body = request(port, "GET", "/js/app.js")
    assert status == 200 and headers["Content-Type"] == "text/javascript; charset=utf-8" and body

    status, _, body = request(port, "GET", "/", host=f"evil.example:{port}")
    assert status == 403 and json.loads(body)["error"] == "bad Host header"
    for method, path, cmd in [("GET", "/poll", None), ("POST", "/cmd", {"page": True, "cmd": "lock", "args": {}})]:
        status, _, body = request(port, method, path, cmd, origin="http://evil.example")
        assert status == 403 and json.loads(body)["error"] == "cross-origin requests are not allowed"
    # page input runs in order and its snapshot comes after the reply: wait for a later input to show
    assert page(port, "key", name="up") == OK
    assert not poll_until(port, lambda s: shows(s, "Taps: 1"))["status"]["locked"]


def test_page_tap_wait_if_pending_and_shot(window):
    port = window.port
    snap = poll(port)
    assert snap["log"] and poll(port, log=snap["log_next"])["log"] == []
    t = next(t for t in snap["texts"] if t["text"] == "Tap me")
    x, y = t["x"] + t["w"] // 2, t["y"] + t["h"] // 2
    assert page(port, "pointer", phase="down", x=x, y=y) == OK
    assert page(port, "pointer", phase="up", x=x, y=y) == OK
    tapped = poll_until(port, lambda s: shows(s, "Taps: 1") and s["frame"] is not None, frame=snap["frame"]["seq"])
    assert tapped["frame"]["seq"] != snap["frame"]["seq"] and tapped["frame"]["bits"] != snap["frame"]["bits"]
    assert not tapped["status"]["paused"] and not tapped["frozen"]

    assert page(port, "wait", ms=60_000) == OK
    jumped = poll_until(port, lambda s: when(s) - when(tapped) >= timedelta(minutes=1))
    assert when(jumped) - when(tapped) < timedelta(minutes=1, seconds=10)

    assert page(port, "lock", if_pending=["confirm"]) == {**OK, "skipped": True}
    assert page(port, "key", name="up") == OK
    assert not poll_until(port, lambda s: shows(s, "Taps: 2"))["status"]["locked"]
    assert page(port, "lock") == OK
    poll_until(port, lambda s: s["status"]["locked"])
    assert page(port, "unlock") == OK
    poll_until(port, lambda s: not s["status"]["locked"])

    r = page(port, "shot")
    shot = Path(r["shot"])
    assert r == {**OK, "shot": str(shot)}
    assert shot.parent.resolve() == (window.state / "shots").resolve() and shot.suffix == ".png"
    assert shot.read_bytes().startswith(b"\x89PNG")


def test_real_time_runs_and_a_remote_verb_freezes_it(window, cli):
    port = window.port
    first = poll(port)
    assert first["window"] is True and not first["frozen"] and not first["status"]["paused"]
    poll_until(port, lambda s: when(s) > when(first))

    assert cli("texts").returncode == 0
    frozen = poll_until(port, lambda s: s["frozen"])
    assert frozen["status"]["paused"]
    time.sleep(1.1)  # past a second boundary, where running time would bump the version
    still = poll(port)
    assert (still["version"], still["status"]["time"]) == (frozen["version"], frozen["status"]["time"])

    assert page(port, "set_paused", paused=False) == OK
    resumed = poll_until(port, lambda s: not s["frozen"] and not s["status"]["paused"])
    poll_until(port, lambda s: when(s) > when(resumed))


def test_second_window_for_the_same_app_reports_the_running_one(window, cli, tmp_path):
    info = window.info
    r = cli(
        "window", HELLO, "--no-open", "--port", "0", "--state", window.state, "--fixtures", tmp_path / "fx", timeout=20
    )
    assert r.returncode == 0, r.stderr
    assert r.stdout == f"inkemu window: http://127.0.0.1:{info['port']}/ (already running, pid {info['pid']})\n"
    assert r.stderr == "inkemu window: options ignored: the running daemon keeps its own; run inkemu stop first\n"
    assert window.proc.poll() is None and window.info == info
    assert poll(info["port"])["stopped"] is False


ASKING = (
    "got = 'none'\nfunction on_load(c) c.input:text({title='Name', text='Ann'}, "
    "function(c, s) got = s; c:invalidate() end) end\n"
    "function on_draw(c, g) g:clear(0); g:text(0, 0, 'got ' .. got) end\n"
)


def test_text_dialog_from_the_page_field(start_serve, make_app):
    port = start_serve(make_app(ASKING), verb="window").port
    poll_until(port, lambda s: (s["status"]["pending"] or {}).get("kind") == "text")
    assert page(port, "submit_text", text="Привет", if_pending=["text", "edit"]) == OK
    done = poll_until(port, lambda s: shows(s, "got Привет"))
    assert done["status"]["pending"] is None


LEAVING = "function on_leave(c) c.storage:write('left', 'yes'); c.state.left = 'yes' end\n"


@pytest.mark.parametrize("how", ["page", "sigint", "sigterm"])
def test_stop_leaves_the_app_and_cleans_up(start_serve, make_app, how):
    w = start_serve(make_app(LEAVING), verb="window")
    port = w.port
    assert page(port, "set_paused", paused=True) == OK
    version = poll_until(port, lambda s: s["status"]["paused"])["version"]
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=10)) as parked:
        parked.request("GET", f"/poll?since={version}", headers={"Origin": f"http://127.0.0.1:{port}"})
        # tiny_http reads each connection on its own thread: give it time to take the request before close();
        # the clock is paused, so only the stop can end this poll
        time.sleep(0.3)
        assert poll(port)["version"] == version
        if how == "page":
            assert page(port, "stop") == OK
        else:
            w.proc.send_signal(signal.SIGINT if how == "sigint" else signal.SIGTERM)
        assert json.loads(parked.getresponse().read())["stopped"] is True
    assert w.wait_exit() == 0, w.errfile.read_text()
    assert w.outfile.read_text() == f"inkemu window: http://127.0.0.1:{port}/ (Ctrl+C or Stop on the page ends it)\n"
    assert not (w.root / "daemon.json").exists()
    assert (w.state / "files" / "left").read_text() == "yes"
    assert json.loads((w.state / "state.json").read_text(encoding="utf-8"))["left"] == "yes"
