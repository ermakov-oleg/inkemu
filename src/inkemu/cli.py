import signal
import sys
import threading
from collections.abc import Callable

from . import _core


def _native(fn: Callable[..., int], *args) -> int:
    """Runs `fn` in Rust with the default SIGINT action: Python's handler only sets a flag Rust never checks."""
    # Rust writes to fd 1/2 directly
    sys.stdout.flush()
    sys.stderr.flush()
    if threading.current_thread() is not threading.main_thread():
        return fn(*args)
    previous = signal.signal(signal.SIGINT, signal.SIG_DFL)
    try:
        return fn(*args)
    finally:
        # None: the old handler was not installed from Python and cannot be put back
        if previous is not None:
            signal.signal(signal.SIGINT, previous)


def main(argv: list[str] | None = None) -> int:
    return _native(_core.cli_main, sys.argv[1:] if argv is None else argv)


def mcp_main() -> int:
    return _native(_core.mcp_main, sys.executable)
