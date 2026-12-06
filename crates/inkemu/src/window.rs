//! The page side of the daemon without HTTP: page input, real time and the `/poll` snapshot.
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use inkcore::clock::civil;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::command::{execute, save_shot, status_json, texts, CmdResult, StatusJson, Text};
use crate::session::local_offset_at_utc;
use crate::Session;

/// How often real time reaches the clock.
const TICK: Duration = Duration::from_millis(100);
/// A sleeping laptop must not fast-forward the app by hours.
const MAX_STEP_MS: u64 = 5000;

// ---- page input ------------------------------------------------------------------------------------

/// The answer to one page input; `stop` and `unfreeze` are for the caller and stay out of the JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PageReply {
    ok: bool,
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shot: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    skipped: bool,
    /// `stop` ran: the caller stops the daemon.
    #[serde(skip)]
    pub(crate) stop: bool,
    /// `set_paused` ran: the clock is no longer frozen by a remote command.
    #[serde(skip)]
    unfreeze: bool,
}

impl PageReply {
    fn failed(error: String) -> PageReply {
        PageReply {
            error: Some(error),
            ..PageReply::default()
        }
    }
}

enum Input {
    Pointer(String, i32, i32),
    DoubleTap(i32, i32),
    Key(String),
    SubmitText(String),
    Answer(bool),
    Wait(i64),
    Lock,
    Unlock,
    Reload,
    Restart,
    SetPaused(bool),
    Shot,
    Stop,
}

fn arg<'a>(cmd: &str, args: &'a Map<String, Value>, k: &str) -> Result<&'a Value, String> {
    args.get(k).ok_or_else(|| format!("{cmd}: missing {k}"))
}

fn int32(cmd: &str, args: &Map<String, Value>, k: &str) -> Result<i32, String> {
    let n = arg(cmd, args, k)?
        .as_i64()
        .ok_or_else(|| format!("{cmd}: {k} must be an integer"))?;
    i32::try_from(n).map_err(|_| format!("{cmd}: {k} must be a 32-bit integer"))
}

fn string(cmd: &str, args: &Map<String, Value>, k: &str) -> Result<String, String> {
    arg(cmd, args, k)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{cmd}: {k} must be a string"))
}

fn flag(cmd: &str, args: &Map<String, Value>, k: &str) -> Result<bool, String> {
    arg(cmd, args, k)?
        .as_bool()
        .ok_or_else(|| format!("{cmd}: {k} must be true or false"))
}

fn parse(cmd: &str, a: &Map<String, Value>) -> Result<Input, String> {
    Ok(match cmd {
        "pointer" => Input::Pointer(
            string(cmd, a, "phase")?,
            int32(cmd, a, "x")?,
            int32(cmd, a, "y")?,
        ),
        "double_tap" => Input::DoubleTap(int32(cmd, a, "x")?, int32(cmd, a, "y")?),
        "key" => Input::Key(string(cmd, a, "name")?),
        "submit_text" => Input::SubmitText(string(cmd, a, "text")?),
        "answer" => Input::Answer(flag(cmd, a, "ok")?),
        "wait" => Input::Wait(
            arg(cmd, a, "ms")?
                .as_i64()
                .filter(|ms| *ms >= 0)
                .ok_or_else(|| format!("{cmd}: ms must be a non-negative integer"))?,
        ),
        "lock" => Input::Lock,
        "unlock" => Input::Unlock,
        "reload" => Input::Reload,
        "restart" => Input::Restart,
        "set_paused" => Input::SetPaused(flag(cmd, a, "paused")?),
        "shot" => Input::Shot,
        "stop" => Input::Stop,
        _ => return Err(format!("unknown page command {cmd:?}")),
    })
}

/// The dialog kinds `if_pending` lets the input run for; None: no condition.
fn if_pending(cmd: &str, a: &Map<String, Value>) -> Result<Option<Vec<String>>, String> {
    let bad = || format!("{cmd}: if_pending must be a list of strings");
    match a.get("if_pending") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(kinds)) => kinds
            .iter()
            .map(|k| k.as_str().map(str::to_owned).ok_or_else(bad))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(bad()),
    }
}

/// `YYYYmmdd-HHMMSS.png` of a moment in local time, as the 0.1 window's `S`.
fn shot_name(utc_sec: i64, offset_sec: i32) -> String {
    let (y, mo, d, h, mi, s, _) = civil((utc_sec + i64::from(offset_sec)) * 1000);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.png")
}

fn shot_name_now() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    shot_name(now, local_offset_at_utc(now))
}

/// Runs one page input. Unlike a remote command it never pauses the clock. Arguments are checked before
/// `if_pending`, so a bad input fails whatever dialog is open.
fn run_page(s: &mut Session, cmd: &str, args: &Map<String, Value>) -> PageReply {
    let checked = parse(cmd, args).and_then(|input| Ok((input, if_pending(cmd, args)?)));
    let (input, kinds) = match checked {
        Ok(c) => c,
        Err(e) => return PageReply::failed(e),
    };
    if let Some(kinds) = kinds {
        let pending = s.status().pending.map(|p| p.kind);
        if !pending.is_some_and(|k| kinds.iter().any(|want| want == k)) {
            return PageReply {
                ok: true,
                skipped: true,
                ..PageReply::default()
            };
        }
    }
    let mut reply = PageReply::default();
    let outcome = match input {
        Input::Pointer(phase, x, y) => s.pointer(&phase, x, y),
        Input::DoubleTap(x, y) => s.double_tap(x, y),
        Input::Key(name) => s.key(&name),
        Input::SubmitText(text) => s.submit_text(&text),
        Input::Answer(ok) => s.answer(ok),
        Input::Wait(ms) => s.wait(ms),
        Input::Lock => {
            s.lock();
            Ok(())
        }
        Input::Unlock => {
            s.unlock();
            Ok(())
        }
        Input::Reload => {
            s.reload();
            Ok(())
        }
        Input::Restart => {
            s.restart();
            Ok(())
        }
        Input::SetPaused(paused) => {
            s.set_paused(paused);
            reply.unfreeze = true;
            Ok(())
        }
        Input::Shot => {
            let path = s.state_dir().join("shots").join(shot_name_now());
            save_shot(s, &path).map(|()| reply.shot = Some(path.to_string_lossy().into_owned()))
        }
        Input::Stop => {
            reply.stop = true;
            Ok(())
        }
    };
    reply.ok = outcome.is_ok();
    reply.error = outcome.err();
    reply
}

// ---- real time -------------------------------------------------------------------------------------

/// Lets real time pass on the virtual clock, as `web/js/worker.js` `catchUp`.
struct RealTime {
    /// The real moment the virtual clock has caught up to; it keeps the sub-millisecond fraction.
    base: Instant,
    last_tick: Instant,
}

impl RealTime {
    fn new(now: Instant) -> RealTime {
        RealTime {
            base: now,
            last_tick: now,
        }
    }

    /// Called as often as the caller likes: catches up at most every [`TICK`].
    fn tick(&mut self, s: &mut Session, now: Instant) {
        if s.status().paused {
            self.base = now;
        } else if now.saturating_duration_since(self.last_tick) >= TICK {
            self.last_tick = now;
            self.advance(s, now);
        }
    }

    /// Advances the clock by the real time since the last catch-up, at most [`MAX_STEP_MS`]; nothing while paused.
    fn catch_up(&mut self, s: &mut Session, now: Instant) {
        if s.status().paused {
            self.base = now;
        } else {
            self.advance(s, now);
        }
    }

    fn advance(&mut self, s: &mut Session, now: Instant) {
        let elapsed = now.saturating_duration_since(self.base);
        let ms = if elapsed > Duration::from_millis(MAX_STEP_MS) {
            self.base = now;
            MAX_STEP_MS
        } else {
            let ms = elapsed.as_millis() as u64;
            self.base += Duration::from_millis(ms);
            ms
        };
        if ms > 0 {
            // only a negative duration fails
            let _ = s.advance(ms as i64);
        }
    }

    /// Real time up to `now` does not count: the clock was just unpaused.
    fn rebase(&mut self, now: Instant) {
        self.base = now;
    }
}

// ---- snapshot --------------------------------------------------------------------------------------

/// The screen with every plate, as `web/js/core.js` `frame(true)` gives it, in base64.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct FrameJson {
    seq: u64,
    w: u32,
    h: u32,
    /// Rows of `ceil(w / 8)` bytes, MSB first, set bit = white.
    bits: String,
    /// `w * h` bytes 255, 170, 85, 0 for a gray frame.
    gray: Option<String>,
}

fn encode_frame(s: &Session, seq: u64) -> FrameJson {
    let f = s.frame(true);
    FrameJson {
        seq,
        w: f.w,
        h: f.h,
        bits: B64.encode(f.packed()),
        gray: s.core().frame_gray().map(|g| B64.encode(g.gray_bytes())),
    }
}

/// Everything `/poll` answers with.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub(crate) version: u64,
    pub(crate) stopped: bool,
    window: bool,
    frozen: bool,
    status: StatusJson,
    texts: Vec<Text>,
    errors: Vec<String>,
    log: Arc<Vec<String>>,
    frame: Arc<FrameJson>,
}

impl Snapshot {
    /// The `/poll` body: log lines from `log_from` on (all when None), the frame unless it is `frame_seq`.
    pub fn body(&self, log_from: Option<u64>, frame_seq: Option<u64>) -> String {
        #[derive(Serialize)]
        struct Body<'a> {
            version: u64,
            stopped: bool,
            window: bool,
            frozen: bool,
            status: &'a StatusJson,
            texts: &'a [Text],
            errors: &'a [String],
            log: &'a [String],
            log_next: usize,
            frame: Option<&'a FrameJson>,
        }
        let from = log_from.map_or(0, |l| usize::try_from(l).unwrap_or(usize::MAX));
        let body = Body {
            version: self.version,
            stopped: self.stopped,
            window: self.window,
            frozen: self.frozen,
            status: &self.status,
            texts: &self.texts,
            errors: &self.errors,
            log: self.log.get(from..).unwrap_or_default(),
            log_next: self.log.len(),
            frame: (frame_seq != Some(self.frame.seq)).then_some(&*self.frame),
        };
        serde_json::to_string(&body).expect("strings, numbers and bools always serialize")
    }
}

/// What makes a new snapshot version: the clock counts to the second only, a 100 ms tick alone is no change.
#[derive(PartialEq)]
struct Key {
    status: StatusJson,
    frozen: bool,
    seq: u64,
    errors: usize,
    log: usize,
    stopped: bool,
}

/// Builds snapshots, reusing the encoded frame and the log while they do not change.
struct SnapshotBuilder {
    window: bool,
    version: u64,
    key: Option<Key>,
    frame: Option<Arc<FrameJson>>,
    log: Arc<Vec<String>>,
}

impl SnapshotBuilder {
    fn new(window: bool) -> SnapshotBuilder {
        SnapshotBuilder {
            window,
            version: 0,
            key: None,
            frame: None,
            log: Arc::default(),
        }
    }

    /// A snapshot with the next version when anything the page shows changed since the last one, else None.
    fn build(&mut self, s: &Session, frozen: bool, stopped: bool) -> Option<Arc<Snapshot>> {
        // first: frame_seq borrows the core mutably, so no log()/errors() Ref may be alive
        let seq = s.core().frame_seq();
        let status = status_json(s);
        let mut cut = status.clone();
        cut.time = cut.time.chars().take(19).collect();
        let key = Key {
            status: cut,
            frozen,
            seq,
            errors: s.core().errors().len(),
            log: s.core().log().len(),
            stopped,
        };
        if self.key.as_ref() == Some(&key) {
            return None;
        }
        let frame = match &self.frame {
            Some(f) if f.seq == seq => f.clone(),
            _ => Arc::new(encode_frame(s, seq)),
        };
        self.frame = Some(frame.clone());
        // the core's log only grows
        if self.log.len() != key.log {
            self.log = Arc::new(s.core().log().to_vec());
        }
        self.key = Some(key);
        self.version += 1;
        Some(Arc::new(Snapshot {
            version: self.version,
            stopped,
            window: self.window,
            frozen,
            status,
            texts: texts(s),
            errors: s.core().errors().to_vec(),
            log: self.log.clone(),
            frame,
        }))
    }
}

// ---- the page side of one daemon -------------------------------------------------------------------

/// Real time (for `inkemu window` only), the remote freeze and the snapshots of one daemon.
pub struct PageState {
    real_time: Option<RealTime>,
    frozen: bool,
    snapshots: SnapshotBuilder,
}

impl PageState {
    pub fn new(window: bool, now: Instant) -> PageState {
        PageState {
            real_time: window.then(|| RealTime::new(now)),
            frozen: false,
            snapshots: SnapshotBuilder::new(window),
        }
    }

    /// The clock is paused by a remote command.
    #[cfg(test)]
    fn frozen(&self) -> bool {
        self.frozen
    }

    /// A page input; real time catches up before a pointer event or a double tap, as the 0.1 window's release.
    pub fn page(
        &mut self,
        s: &mut Session,
        cmd: &str,
        args: &Map<String, Value>,
        now: Instant,
    ) -> PageReply {
        if let Some(rt) = &mut self.real_time {
            if cmd == "pointer" || cmd == "double_tap" {
                rt.catch_up(s, now);
            }
        }
        let reply = run_page(s, cmd, args);
        if reply.unfreeze {
            self.frozen = false;
            self.rebase(now);
        }
        reply
    }

    /// A remote command (CLI/MCP verb): it freezes the clock, `resume` unfreezes.
    pub fn remote(
        &mut self,
        s: &mut Session,
        cmd: &str,
        args: &Map<String, Value>,
        now: Instant,
    ) -> CmdResult {
        let result = execute(s, cmd, args);
        self.frozen = result.status.paused;
        self.rebase(now);
        result
    }

    /// Lets real time pass; nothing without real time.
    pub fn tick(&mut self, s: &mut Session, now: Instant) {
        if let Some(rt) = &mut self.real_time {
            rt.tick(s, now);
        }
    }

    /// See [`SnapshotBuilder::build`].
    pub fn snapshot(&mut self, s: &Session, stopped: bool) -> Option<Arc<Snapshot>> {
        self.snapshots.build(s, self.frozen, stopped)
    }

    fn rebase(&mut self, now: Instant) {
        if let Some(rt) = &mut self.real_time {
            rt.rebase(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionOptions;
    use serde_json::json;
    use std::path::Path;

    fn hello(tmp: &Path) -> Session {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello");
        open(&app, tmp)
    }

    fn open(app: &Path, tmp: &Path) -> Session {
        let opts = SessionOptions {
            state_dir: Some(tmp.join("state")),
            fixtures_dir: Some(tmp.join("fixtures")),
            secrets_file: Some(tmp.join("secrets.json")),
            start_time: Some("2026-11-20T09:00:00".into()),
            ..SessionOptions::default()
        };
        Session::open(app, opts).unwrap()
    }

    fn args(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn page(s: &mut Session, cmd: &str, a: Value) -> PageReply {
        run_page(s, cmd, &args(a))
    }

    fn has_text(s: &Session, needle: &str) -> bool {
        texts(s).iter().any(|t| t.text.contains(needle))
    }

    fn clock(s: &Session) -> i64 {
        s.core().clock_ms()
    }

    const TAP_ME: (i32, i32) = (240, 600);

    #[test]
    fn pointer_taps_without_pausing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let (x, y) = TAP_ME;
        for phase in ["down", "up"] {
            let r = page(&mut s, "pointer", json!({"phase": phase, "x": x, "y": y}));
            assert_eq!(
                r,
                PageReply {
                    ok: true,
                    ..PageReply::default()
                }
            );
        }
        assert!(!s.status().paused);
        assert!(has_text(&s, "Taps: 1"));
        assert!(page(&mut s, "double_tap", json!({"x": x, "y": y})).ok);
        assert!(page(&mut s, "key", json!({"name": "up"})).ok);
        assert!(!s.status().paused);
    }

    #[test]
    fn page_input_is_checked_and_names_the_field() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut err = |cmd: &str, a: Value| {
            let r = run_page(&mut s, cmd, &args(a));
            assert!(!r.ok && !r.skipped && !r.stop && !r.unfreeze, "{r:?}");
            r.error.unwrap()
        };
        assert_eq!(err("tap", json!({})), r#"unknown page command "tap""#);
        let xy = |x: Value| json!({"phase": "down", "x": x, "y": 1});
        for bad in [json!("1"), json!(1.0), json!(true), json!(null)] {
            assert_eq!(err("pointer", xy(bad)), "pointer: x must be an integer");
        }
        assert_eq!(
            err("pointer", xy(json!(2147483648_i64))),
            "pointer: x must be a 32-bit integer"
        );
        assert_eq!(
            err("pointer", json!({"phase": "down", "x": 1})),
            "pointer: missing y"
        );
        assert_eq!(
            err("pointer", json!({"phase": 1, "x": 1, "y": 1})),
            "pointer: phase must be a string"
        );
        assert!(err("pointer", json!({"phase": "drag", "x": 1, "y": 1}))
            .starts_with("unknown pointer phase 'drag'"));
        assert_eq!(err("double_tap", json!({"x": 1})), "double_tap: missing y");
        assert_eq!(err("key", json!({"name": 3})), "key: name must be a string");
        assert!(err("key", json!({"name": "home"})).starts_with("unknown key 'home'"));
        assert_eq!(err("submit_text", json!({})), "submit_text: missing text");
        assert_eq!(
            err("answer", json!({"ok": "yes"})),
            "answer: ok must be true or false"
        );
        for bad in [
            json!(-1),
            json!(1.5),
            json!("5"),
            json!(9223372036854775808_u64),
        ] {
            assert_eq!(
                err("wait", json!({ "ms": bad })),
                "wait: ms must be a non-negative integer"
            );
        }
        assert_eq!(
            err("set_paused", json!({"paused": 0})),
            "set_paused: paused must be true or false"
        );
        for bad in [json!("confirm"), json!([1]), json!({})] {
            assert_eq!(
                err("lock", json!({ "if_pending": bad })),
                "lock: if_pending must be a list of strings"
            );
        }
        assert!(!s.status().locked && !s.status().paused);
    }

    #[test]
    fn if_pending_runs_only_for_the_listed_dialog() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let skipped = PageReply {
            ok: true,
            skipped: true,
            ..PageReply::default()
        };
        let key_up = |kinds: Value| json!({"name": "up", "if_pending": kinds});
        assert_eq!(page(&mut s, "key", key_up(json!(["confirm"]))), skipped);
        assert!(has_text(&s, "Taps: 0"), "a skipped input does not run");
        assert!(page(&mut s, "key", key_up(json!(null))).ok);
        assert!(has_text(&s, "Taps: 1"));
        s.lua_exec("ctx.dialog:confirm({title = 'Sure?'}, function() end)")
            .unwrap();
        let kind = s.status().pending.unwrap().kind;
        let answer = |kinds: Value| json!({"ok": true, "if_pending": kinds});
        assert_eq!(page(&mut s, "answer", answer(json!([]))), skipped);
        assert_eq!(page(&mut s, "answer", answer(json!(["text"]))), skipped);
        assert!(s.status().pending.is_some());
        let r = page(&mut s, "answer", answer(json!(["text", kind])));
        assert_eq!(
            r,
            PageReply {
                ok: true,
                ..PageReply::default()
            }
        );
        assert!(s.status().pending.is_none());
        // the arguments are checked first
        assert!(!page(&mut s, "answer", json!({"ok": 1, "if_pending": []})).ok);
    }

    #[test]
    fn set_paused_stop_wait_and_the_reply_json() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let r = page(&mut s, "set_paused", json!({"paused": true}));
        assert!(r.ok && r.unfreeze && !r.stop);
        assert!(s.status().paused);
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"ok":true,"error":null}"#
        );
        assert!(page(&mut s, "set_paused", json!({"paused": false})).unfreeze);
        assert!(!s.status().paused);
        let r = page(&mut s, "stop", json!({}));
        assert!(r.ok && r.stop && !r.unfreeze);
        let t = clock(&s);
        assert!(page(&mut s, "wait", json!({"ms": 60000})).ok);
        assert_eq!(clock(&s), t + 60000);
        let skipped = page(&mut s, "lock", json!({"if_pending": []}));
        assert_eq!(
            serde_json::to_string(&skipped).unwrap(),
            r#"{"ok":true,"error":null,"skipped":true}"#
        );
        let failed = page(&mut s, "x", json!({}));
        assert_eq!(
            serde_json::to_value(&failed).unwrap(),
            json!({"ok": false, "error": "unknown page command \"x\""})
        );
        for cmd in ["lock", "unlock", "reload", "restart"] {
            assert!(page(&mut s, cmd, json!({})).ok, "{cmd}");
        }
        assert!(!s.status().paused);
    }

    #[test]
    fn shot_is_named_by_local_time() {
        assert_eq!(shot_name(0, 0), "19700101-000000.png");
        // 2026-12-06T23:30:05Z at UTC+1
        assert_eq!(shot_name(1_796_599_805, 3600), "20261207-003005.png");
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let r = page(&mut s, "shot", json!({}));
        assert!(r.ok, "{:?}", r.error);
        let path = std::path::PathBuf::from(r.shot.clone().unwrap());
        assert_eq!(
            path.parent(),
            Some(tmp.path().join("state/shots").as_path())
        );
        let name = path.file_name().unwrap().to_str().unwrap();
        let digits: String = name.chars().filter(char::is_ascii_digit).collect();
        assert_eq!(
            (name.len(), digits.len(), &name[8..9], &name[15..]),
            (19, 14, "-", ".png")
        );
        assert_eq!(&std::fs::read(&path).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(
            v,
            json!({"ok": true, "error": null, "shot": path.to_str().unwrap()})
        );
    }

    // ---- real time ---------------------------------------------------------------------------------

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn tick_keeps_the_cadence_the_fraction_and_the_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let t0 = Instant::now();
        let mut rt = RealTime::new(t0);
        let c0 = clock(&s);
        rt.tick(&mut s, t0 + ms(99));
        assert_eq!(clock(&s), c0, "no tick before 100 ms");
        let step = Duration::from_micros(100_400);
        for i in 1..=3 {
            rt.tick(&mut s, t0 + step * i);
        }
        assert_eq!(clock(&s), c0 + 301, "100 + 100 + 101: the fraction is kept");
        rt.tick(&mut s, t0 + step * 3 + ms(7000));
        assert_eq!(clock(&s), c0 + 5301, "at most 5 s at once");
        rt.tick(&mut s, t0 + step * 3 + ms(7100));
        assert_eq!(clock(&s), c0 + 5401, "the base moved to now after the cap");
    }

    #[test]
    fn a_paused_clock_does_not_fast_forward_when_unpaused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let t0 = Instant::now();
        let mut rt = RealTime::new(t0);
        let c0 = clock(&s);
        s.set_paused(true);
        rt.tick(&mut s, t0 + ms(1000));
        assert_eq!(clock(&s), c0);
        s.set_paused(false);
        rt.tick(&mut s, t0 + ms(1100));
        assert_eq!(
            clock(&s),
            c0 + 100,
            "the base followed real time while paused"
        );
        // unpaused between ticks: only the explicit rebase keeps the gap out
        s.set_paused(true);
        rt.tick(&mut s, t0 + ms(1150));
        s.set_paused(false);
        rt.rebase(t0 + ms(1180));
        rt.tick(&mut s, t0 + ms(1200));
        assert_eq!(clock(&s), c0 + 120);
    }

    #[test]
    fn page_state_catches_up_before_a_pointer_and_tracks_the_freeze() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let t0 = Instant::now();
        let mut p = PageState::new(true, t0);
        let c0 = clock(&s);
        let down = args(json!({"phase": "down", "x": 10, "y": 10}));
        assert!(p.page(&mut s, "pointer", &down, t0 + ms(2000)).ok);
        assert_eq!(clock(&s), c0 + 2000, "real time reached the clock first");
        let wait0 = args(json!({"ms": 0}));
        assert!(p.page(&mut s, "wait", &wait0, t0 + ms(3000)).ok);
        assert_eq!(clock(&s), c0 + 2000, "only pointer and double_tap catch up");
        let r = p.remote(&mut s, "state", &Map::new(), t0 + ms(3000));
        assert!(r.ok && r.status.paused && p.frozen());
        p.tick(&mut s, t0 + ms(4000));
        assert_eq!(clock(&s), c0 + 2000, "a frozen clock stands");
        let unpause = args(json!({"paused": false}));
        assert!(p.page(&mut s, "set_paused", &unpause, t0 + ms(4050)).ok);
        assert!(!p.frozen() && !s.status().paused);
        p.tick(&mut s, t0 + ms(4100));
        assert_eq!(clock(&s), c0 + 2050, "unpausing does not fast-forward");
        p.remote(&mut s, "state", &Map::new(), t0 + ms(4200));
        assert!(p.frozen());
        let r = p.remote(&mut s, "resume", &Map::new(), t0 + ms(9000));
        assert!(r.ok && !p.frozen() && !s.status().paused);
        p.tick(&mut s, t0 + ms(9100));
        assert_eq!(clock(&s), c0 + 2150);
        // without real time nothing moves on its own
        let mut serve = PageState::new(false, t0);
        serve.page(&mut s, "pointer", &down, t0 + ms(20000));
        serve.tick(&mut s, t0 + ms(30000));
        assert_eq!(clock(&s), c0 + 2150);
    }

    #[test]
    fn a_dialog_does_not_stop_real_time() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        s.lua_exec("ctx.dialog:confirm({title = 'Sure?'}, function() end)")
            .unwrap();
        let t0 = Instant::now();
        let mut p = PageState::new(true, t0);
        let c0 = clock(&s);
        p.tick(&mut s, t0 + ms(100));
        assert_eq!(clock(&s), c0 + 100);
        assert!(s.status().pending.is_some());
    }

    #[test]
    fn page_lifecycle_input_keeps_a_remote_freeze() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let t0 = Instant::now();
        let mut p = PageState::new(true, t0);
        p.remote(&mut s, "state", &Map::new(), t0);
        for cmd in ["lock", "unlock", "reload", "restart"] {
            assert!(p.page(&mut s, cmd, &Map::new(), t0).ok, "{cmd}");
            assert!(p.frozen() && s.status().paused, "{cmd}");
        }
    }

    // ---- snapshot ----------------------------------------------------------------------------------

    fn decode(b64: &str) -> Vec<u8> {
        B64.decode(b64).unwrap()
    }

    #[test]
    fn snapshot_versions_follow_what_the_page_shows() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut b = SnapshotBuilder::new(true);
        let first = b.build(&s, false, false).unwrap();
        assert_eq!(
            (first.version, first.window, first.frozen, first.stopped),
            (1, true, false, false)
        );
        assert!(b.build(&s, false, false).is_none());
        s.advance(100).unwrap();
        assert!(
            b.build(&s, false, false).is_none(),
            "the clock counts to the second"
        );
        s.advance(900).unwrap();
        let next = b.build(&s, false, false).unwrap();
        assert_eq!(next.version, 2);
        assert_eq!(next.status.time, "2026-11-20T09:00:01.000");
        assert!(
            Arc::ptr_eq(&first.frame, &next.frame),
            "the same frame is not encoded again"
        );
        assert!(Arc::ptr_eq(&first.log, &next.log));
        assert_eq!(b.build(&s, true, false).unwrap().version, 3);
        s.log_line("hi");
        let logged = b.build(&s, true, false).unwrap();
        assert_eq!(logged.version, 4);
        assert!(logged.log.last().is_some_and(|l| l.ends_with(" hi")));
        assert!(!Arc::ptr_eq(&next.log, &logged.log));
        let (x, y) = TAP_ME;
        s.tap(x, y).unwrap();
        let tapped = b.build(&s, true, false).unwrap();
        assert!(tapped.frame.seq > first.frame.seq);
        assert!(tapped.texts.iter().any(|t| t.text == "Taps: 1"));
        let stopped = b.build(&s, true, true).unwrap();
        assert!(stopped.stopped && stopped.version > tapped.version);
        assert!(b.build(&s, true, true).is_none());
    }

    #[test]
    fn snapshot_frame_is_the_packed_screen_with_its_plates() {
        let tmp = tempfile::tempdir().unwrap();
        let s = hello(tmp.path());
        let snap = SnapshotBuilder::new(false).build(&s, false, false).unwrap();
        let f = &snap.frame;
        assert_eq!((f.w, f.h, f.gray.as_ref()), (480, 800, None));
        let bits = decode(&f.bits);
        assert_eq!(bits.len(), 60 * 800);
        let frame = s.frame(true);
        assert_eq!(bits, frame.packed());
        // set bit = white, MSB first: check against the pixels themselves
        let (mut white, mut black) = (0, 0);
        for y in 0..800 {
            for x in 0..480 {
                let set = bits[y * 60 + x / 8] & (0x80 >> (x % 8)) != 0;
                let paper = frame.get(x as u32, y as u32) == 0;
                assert_eq!(set, paper, "({x}, {y})");
                if paper {
                    white += 1;
                } else {
                    black += 1;
                }
            }
        }
        assert!(white > 0 && black > 0);
    }

    #[test]
    fn snapshot_is_shareable_across_threads() {
        fn shareable<T: Send + Sync>() {}
        shareable::<Arc<Snapshot>>();
    }

    #[test]
    fn snapshot_of_a_gray_frame_carries_the_gray_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("app");
        std::fs::create_dir(&app).unwrap();
        std::fs::write(
            app.join("manifest.json"),
            r#"{"app_id": "grayapp", "entry": "index.lua", "api": "2.11"}"#,
        )
        .unwrap();
        std::fs::write(
            app.join("index.lua"),
            "function on_load(c)\n\
               layer = c.layers:create(4, 4)\n\
               layer:draw(function(g) g:rect(0, 0, 4, 4, {fill = true}) end)\n\
             end\n\
             function on_draw(c, g)\n\
               g:clear(0)\n\
               g:rect(10, 10, 20, 20, {fill = true, color = 8})\n\
               g:image(layer, 0, 50, {gray = true})\n\
             end\n",
        )
        .unwrap();
        let s = open(&app, tmp.path());
        let gray = s.core().frame_gray().expect("a gray frame");
        let snap = SnapshotBuilder::new(false).build(&s, false, false).unwrap();
        let got = decode(snap.frame.gray.as_ref().unwrap());
        assert_eq!(got.len(), 480 * 800);
        assert_eq!(got, gray.gray_bytes());
        assert_eq!(decode(&snap.frame.bits), s.frame(true).packed());
    }

    #[test]
    fn snapshot_body_slices_the_log_and_drops_a_known_frame() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        s.log_line("last");
        let snap = SnapshotBuilder::new(true).build(&s, false, false).unwrap();
        let n = snap.log.len();
        let body = |log: Option<u64>, frame: Option<u64>| -> Value {
            serde_json::from_str(&snap.body(log, frame)).unwrap()
        };
        let all = body(None, None);
        let mut keys: Vec<_> = all.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "errors", "frame", "frozen", "log", "log_next", "status", "stopped", "texts",
                "version", "window"
            ]
        );
        assert_eq!(all["log"].as_array().unwrap().len(), n);
        assert_eq!(all["log_next"], json!(n));
        assert_eq!(all["window"], json!(true));
        assert_eq!(all["status"]["screen"], json!([480, 800]));
        assert_eq!(all["status"], serde_json::to_value(&snap.status).unwrap());
        assert_eq!(
            body(Some(n as u64 - 1), None)["log"],
            json!([snap.log[n - 1]])
        );
        assert!(snap.log[n - 1].ends_with(" last"));
        assert_eq!(body(Some(n as u64), None)["log"], json!([]));
        assert_eq!(body(Some(u64::MAX), None)["log"], json!([]));
        let seq = snap.frame.seq;
        assert_eq!(body(None, Some(seq))["frame"], Value::Null);
        let frame = body(None, Some(seq + 1))["frame"].clone();
        assert_eq!(
            frame,
            json!({"seq": seq, "w": 480, "h": 800, "bits": snap.frame.bits, "gray": null})
        );
    }
}
