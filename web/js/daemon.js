// The page's backend in `inkemu window`: the Rust daemon over HTTP in place of the Wasm worker. See protocol.md.

function fromBase64(s) {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/**
 * The same seam as worker.js `createSession`: `handle(msg)` takes the page's messages, `post(msg)` gets the
 * worker's (`ready`, `frame`, `state`, `error`) plus `note`, `disconnected` and `stopped`. Polling starts at once.
 */
export function connectDaemon({ post, fetchFn = globalThis.fetch, base = '', retryMs = 1000, setTimer = (f, ms) => setTimeout(f, ms) }) {
  let queue = Promise.resolve();
  let version = null;
  let logNext = null;
  let frameSeq = null;
  let readyPosted = false;
  let down = false;
  let dropNoted = false;

  // a throwing page handler must not end polling or the command queue
  function tell(msg) {
    try {
      post(msg);
    } catch (e) {
      console.error(e);
    }
  }

  async function command({ cmd, ifPending }) {
    if (down) {
      if (!dropNoted) {
        dropNoted = true;
        tell({ type: 'note', text: 'the emulator is not reachable; input is dropped until it is back' });
      }
      return;
    }
    const { cmd: name, ...args } = cmd;
    if (ifPending) args.if_pending = ifPending;
    let error;
    try {
      const r = await fetchFn(`${base}/cmd`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ page: true, cmd: name, args }),
      });
      // 400 and 403 carry the same {ok, error} body
      const reply = await r.json();
      if (!reply.ok) error = reply.error;
      else if (reply.shot) tell({ type: 'note', text: `saved ${reply.shot}` });
    } catch (e) {
      error = e?.message ?? e;
    }
    if (error !== undefined) tell({ type: 'error', kind: 'other', message: `${name}: ${error}` });
  }

  function pollUrl() {
    const q = new URLSearchParams();
    // after a failure: answer at once, so the page learns the connection is back even if nothing changed
    if (version !== null && !down) q.set('since', version);
    if (logNext !== null) q.set('log', logNext);
    if (frameSeq !== null) q.set('frame', frameSeq);
    const qs = q.toString();
    return `${base}/poll${qs ? `?${qs}` : ''}`;
  }

  async function pollLoop() {
    for (;;) {
      let body;
      try {
        const r = await fetchFn(pollUrl(), { cache: 'no-store' });
        if (r.status !== 200) throw new Error(`HTTP ${r.status}`);
        body = await r.json();
      } catch {
        if (!down) {
          down = true;
          dropNoted = false;
          tell({ type: 'disconnected' });
        }
        await new Promise((resolve) => setTimer(resolve, retryMs));
        continue;
      }
      // a restarted daemon: this answer was cut by the old cursors, ask again for everything
      if ((version !== null && body.version < version) || (logNext !== null && body.log_next < logNext)) {
        version = logNext = frameSeq = null;
        continue;
      }
      const reconnected = down;
      down = false;
      if (!readyPosted) {
        readyPosted = true;
        tell({ type: 'ready' });
      }
      if (body.frame) {
        const f = body.frame;
        frameSeq = f.seq;
        tell({ type: 'frame', w: f.w, h: f.h, bits: fromBase64(f.bits), gray: f.gray ? fromBase64(f.gray) : null, seq: f.seq });
      }
      if (body.version !== version || reconnected) {
        version = body.version;
        logNext = body.log_next;
        const { status, texts, errors, log, frozen, window } = body;
        tell({ type: 'state', status, texts, errors, log, frozen, window });
      }
      if (body.stopped) {
        tell({ type: 'stopped' });
        return;
      }
    }
  }

  async function handle(msg) {
    switch (msg.type) {
      case 'cmd':
        return command(msg);
      case 'tick':
        return; // the daemon runs real time
      case 'open':
      case 'reload':
        return tell({ type: 'error', kind: 'other', message: `${msg.type}: not available in the window` });
      default:
        tell({ type: 'error', kind: 'other', message: `unknown message ${msg.type}` });
    }
  }

  pollLoop();

  return {
    /** Messages run one at a time, in order. */
    handle(msg) {
      queue = queue.then(() => handle(msg)).catch((e) => tell({ type: 'error', kind: 'other', message: `${msg.type}: ${e?.message ?? e}` }));
      return queue;
    },
  };
}
