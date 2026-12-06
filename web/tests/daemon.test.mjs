// The page's daemon backend against a scripted fetch: every request waits until the test answers it.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { connectDaemon } from '../js/daemon.js';

const settle = () => new Promise((resolve) => setImmediate(resolve));
const b64 = (bytes) => Buffer.from(bytes).toString('base64');
const reply = (body, status = 200) => ({ status, ok: status === 200, json: async () => body });

function harness({ post } = {}) {
  const msgs = [];
  const requests = [];
  const timers = [];
  const fetchFn = (url, init = {}) =>
    new Promise((resolve, reject) => requests.push({ url, init, resolve, reject, answered: false }));
  const d = connectDaemon({ post: post?.(msgs) ?? ((m) => msgs.push(m)), fetchFn, retryMs: 250, setTimer: (f, ms) => timers.push({ f, ms }) });
  const open = (path) => requests.filter((r) => !r.answered && r.url.startsWith(path));
  const take = (path) => {
    const [r] = open(path);
    assert.ok(r, `no open request to ${path}`);
    r.answered = true;
    return r;
  };
  return {
    d,
    msgs,
    requests,
    timers,
    open,
    /** Answers the open poll; returns its query. */
    async poll(body, status = 200) {
      const r = take('/poll');
      r.resolve(reply(body, status));
      await settle();
      return Object.fromEntries(new URL(r.url, 'http://x').searchParams);
    },
    async failPoll() {
      const r = take('/poll');
      r.reject(new TypeError('Failed to fetch'));
      await settle();
      return Object.fromEntries(new URL(r.url, 'http://x').searchParams);
    },
    async answerCmd(body) {
      const r = take('/cmd');
      r.resolve(reply(body));
      await settle();
      return { ...r, body: JSON.parse(r.init.body) };
    },
    nextPollQuery() {
      const [r] = open('/poll');
      assert.ok(r, 'no open poll');
      return Object.fromEntries(new URL(r.url, 'http://x').searchParams);
    },
    types: () => msgs.map((m) => m.type),
    take: (type) => msgs.splice(0).filter((m) => m.type === type),
  };
}

const snap = (over = {}) => ({
  version: 3,
  stopped: false,
  window: true,
  frozen: false,
  status: { app_id: 'hello', time: '2026-12-06T10:00:00.000', paused: false, pending: null },
  texts: [{ text: 'Taps: 0', x: 1, y: 2, w: 3, h: 4 }],
  errors: [],
  log: ['one', 'two'],
  log_next: 2,
  frame: { seq: 1, w: 16, h: 2, bits: b64([0xff, 0x00, 0x0f, 0xf0]), gray: null },
  ...over,
});

test('the first poll asks for everything; ready, frame and state follow, and the cursors go into the next poll', async () => {
  const h = harness();
  assert.deepEqual(h.nextPollQuery(), {});
  assert.equal(h.open('/poll')[0].init.cache, 'no-store');
  await h.poll(snap());
  assert.deepEqual(h.types(), ['ready', 'frame', 'state']);
  const [, frame, state] = h.msgs;
  assert.deepEqual(frame, { type: 'frame', w: 16, h: 2, bits: new Uint8Array([0xff, 0x00, 0x0f, 0xf0]), gray: null, seq: 1 });
  assert.deepEqual(state, {
    type: 'state',
    status: snap().status,
    texts: snap().texts,
    errors: [],
    log: ['one', 'two'],
    frozen: false,
    window: true,
  });
  assert.deepEqual(h.nextPollQuery(), { since: '3', log: '2', frame: '1' });
});

test('a gray frame decodes its gray bytes; an unchanged frame keeps the cursor; ready comes once', async () => {
  const h = harness();
  await h.poll(snap({ frame: { seq: 4, w: 2, h: 1, bits: b64([0x40]), gray: b64([255, 85]) } }));
  assert.deepEqual(h.take('frame')[0].gray, new Uint8Array([255, 85]));
  await h.poll(snap({ version: 4, frame: null, log: ['three'], log_next: 3, frozen: true }));
  assert.deepEqual(h.types(), ['state']);
  assert.deepEqual(h.msgs[0].log, ['three']);
  assert.equal(h.msgs[0].frozen, true);
  assert.deepEqual(h.nextPollQuery(), { since: '4', log: '3', frame: '4' });
});

test('an answer with the same version (the wait ran out) posts nothing', async () => {
  const h = harness();
  await h.poll(snap());
  h.msgs.length = 0;
  await h.poll(snap({ frame: null, log: [] }));
  assert.deepEqual(h.msgs, []);
  assert.deepEqual(h.nextPollQuery(), { since: '3', log: '2', frame: '1' });
});

test('stopped: the last state, then stopped, and no more polls', async () => {
  const h = harness();
  await h.poll(snap());
  h.msgs.length = 0;
  await h.poll(snap({ version: 4, stopped: true, frame: null, log: ['bye'], log_next: 3 }));
  assert.deepEqual(h.types(), ['state', 'stopped']);
  assert.deepEqual(h.msgs[0].log, ['bye']);
  assert.equal(h.open('/poll').length, 0);
  assert.equal(h.timers.length, 0);
});

test('a failed poll: disconnected once, retries every retryMs, and the first answer after it posts the state', async () => {
  const h = harness();
  await h.poll(snap());
  h.msgs.length = 0;
  await h.failPoll();
  assert.deepEqual(h.types(), ['disconnected']);
  assert.equal(h.open('/poll').length, 0);
  assert.deepEqual(h.timers.map((t) => t.ms), [250]);
  h.timers.shift().f();
  await settle();
  // the daemon is back but still starting: a non-200 is a failed poll too, and says nothing new
  await h.poll({ ok: false, error: 'the daemon is starting' }, 503);
  assert.deepEqual(h.types(), ['disconnected']);
  h.timers.shift().f();
  await settle();
  // no `since`: the same daemon answers at once, and the page learns the connection is back
  assert.deepEqual(h.nextPollQuery(), { log: '2', frame: '1' });
  h.msgs.length = 0;
  await h.poll(snap({ frame: null, log: [] }));
  assert.deepEqual(h.types(), ['state']);
  assert.deepEqual(h.nextPollQuery(), { since: '3', log: '2', frame: '1' });
  await h.failPoll();
  assert.deepEqual(h.types(), ['state', 'disconnected'], 'disconnected again after a success');
});

test('a restarted daemon (version or log going backwards) resets the cursors and asks again for everything', async () => {
  for (const restarted of [
    // the frame seq happens to match the old one, so its answer to the old cursors has no frame
    snap({ version: 1, frame: null, log: [], log_next: 9 }),
    snap({ version: 50, frame: null, log: [], log_next: 1 }),
  ]) {
    const h = harness();
    await h.poll(snap({ version: 5, log_next: 4 }));
    await h.failPoll();
    h.timers.shift().f();
    await settle();
    h.msgs.length = 0;
    await h.poll(restarted);
    assert.deepEqual(h.msgs, [], 'the answer to the old cursors is dropped');
    assert.deepEqual(h.nextPollQuery(), {});
    await h.poll(snap({ version: restarted.version, log: ['fresh'], log_next: restarted.log_next }));
    assert.deepEqual(h.types(), ['frame', 'state']);
    assert.deepEqual(h.msgs[1].log, ['fresh']);
  }
});

test('commands go out one at a time, in order, as page input', async () => {
  const h = harness();
  const done = [
    h.d.handle({ type: 'cmd', cmd: { cmd: 'pointer', phase: 'down', x: 5, y: 6 } }),
    h.d.handle({ type: 'tick', on: true }),
    h.d.handle({ type: 'cmd', cmd: { cmd: 'answer', ok: true }, ifPending: ['confirm', 'leave'] }),
    h.d.handle({ type: 'cmd', cmd: { cmd: 'lock' } }),
  ];
  await settle();
  assert.equal(h.open('/cmd').length, 1, 'the second command waits for the first reply');
  const first = await h.answerCmd({ ok: true, error: null });
  assert.equal(first.url, '/cmd');
  assert.equal(first.init.method, 'POST');
  assert.deepEqual(first.init.headers, { 'Content-Type': 'application/json' });
  assert.deepEqual(first.body, { page: true, cmd: 'pointer', args: { phase: 'down', x: 5, y: 6 } });
  const second = await h.answerCmd({ ok: true, error: null, skipped: true });
  assert.deepEqual(second.body, { page: true, cmd: 'answer', args: { ok: true, if_pending: ['confirm', 'leave'] } });
  const third = await h.answerCmd({ ok: true, error: null });
  assert.deepEqual(third.body, { page: true, cmd: 'lock', args: {} });
  await Promise.all(done);
  assert.deepEqual(h.msgs, [], 'tick and plain successes post nothing');
});

test('a failed command, a shot and a network error become log messages; the queue keeps going', async () => {
  const h = harness();
  h.d.handle({ type: 'cmd', cmd: { cmd: 'wait', ms: -1 } });
  h.d.handle({ type: 'cmd', cmd: { cmd: 'shot' } });
  h.d.handle({ type: 'cmd', cmd: { cmd: 'reload' } });
  const last = h.d.handle({ type: 'cmd', cmd: { cmd: 'stop' } });
  await settle();
  await h.answerCmd({ ok: false, error: 'ms must be an integer >= 0' });
  await h.answerCmd({ ok: true, error: null, shot: '/state/shots/20261206-100000.png' });
  const r = h.open('/cmd')[0];
  r.answered = true;
  r.reject(new TypeError('Failed to fetch'));
  await settle();
  await h.answerCmd({ ok: true, error: null });
  await last;
  assert.deepEqual(h.msgs, [
    { type: 'error', kind: 'other', message: 'wait: ms must be an integer >= 0' },
    { type: 'note', text: 'saved /state/shots/20261206-100000.png' },
    { type: 'error', kind: 'other', message: 'reload: Failed to fetch' },
  ]);
});

test('open and reload messages are not available in the window', async () => {
  const h = harness();
  await h.d.handle({ type: 'open', files: new Map(), fixtures: new Map(), fonts: null, config: {} });
  await h.d.handle({ type: 'reload', files: new Map() });
  assert.deepEqual(h.msgs, [
    { type: 'error', kind: 'other', message: 'open: not available in the window' },
    { type: 'error', kind: 'other', message: 'reload: not available in the window' },
  ]);
  assert.equal(h.open('/cmd').length, 0);
});

test('base prefixes every URL', async () => {
  const urls = [];
  const d = connectDaemon({
    post: () => {},
    base: 'http://127.0.0.1:7000',
    fetchFn: (url) => {
      urls.push(url);
      return new Promise(() => {});
    },
  });
  d.handle({ type: 'cmd', cmd: { cmd: 'unlock' } });
  await settle();
  assert.deepEqual(urls, ['http://127.0.0.1:7000/poll', 'http://127.0.0.1:7000/cmd']);
});

test('a page handler that throws once does not end polling', async (t) => {
  t.mock.method(console, 'error', () => {});
  let thrown = false;
  const h = harness({
    post: (msgs) => (m) => {
      if (m.type === 'frame' && !thrown) {
        thrown = true;
        throw new Error('draw failed');
      }
      msgs.push(m);
    },
  });
  await h.poll(snap());
  assert.deepEqual(h.types(), ['ready', 'state']);
  assert.deepEqual(h.nextPollQuery(), { since: '3', log: '2', frame: '1' });
  await h.poll(snap({ version: 4, frame: { ...snap().frame, seq: 2 } }));
  assert.deepEqual(h.types(), ['ready', 'state', 'frame', 'state']);
});

test('a message that fails once does not stop the queue', async () => {
  const h = harness();
  h.d.handle({ type: 'cmd' });
  const next = h.d.handle({ type: 'cmd', cmd: { cmd: 'lock' } });
  await settle();
  assert.equal(h.take('error').length, 1);
  assert.deepEqual((await h.answerCmd({ ok: true, error: null })).body, { page: true, cmd: 'lock', args: {} });
  await next;
});

test('while disconnected, input is dropped with one note per disconnect', async () => {
  const h = harness();
  await h.poll(snap());
  await h.failPoll();
  h.msgs.length = 0;
  h.d.handle({ type: 'cmd', cmd: { cmd: 'key', name: 'ok' } });
  h.d.handle({ type: 'cmd', cmd: { cmd: 'stop' } });
  await settle();
  assert.equal(h.open('/cmd').length, 0);
  assert.deepEqual(h.msgs, [{ type: 'note', text: 'the emulator is not reachable; input is dropped until it is back' }]);

  h.timers.shift().f();
  await settle();
  await h.poll(snap({ frame: null, log: [] }));
  h.d.handle({ type: 'cmd', cmd: { cmd: 'lock' } });
  await settle();
  assert.equal(h.open('/cmd').length, 1, 'input goes out again once a poll succeeds');
  await h.answerCmd({ ok: true, error: null });

  await h.failPoll();
  h.msgs.length = 0;
  h.d.handle({ type: 'cmd', cmd: { cmd: 'unlock' } });
  await settle();
  assert.deepEqual(h.types(), ['note'], 'a new disconnect notes again');
});
