//! The command daemon: `daemon.json`, `POST /cmd`, the page and `/poll`, the serve loop and the HTTP client.
use std::io::{self, Read as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::window::{PageState, Snapshot};
use crate::{paths, web_assets, Session};

pub const DEFAULT_PORT: u16 = 7480;
pub const HOST: &str = "127.0.0.1";
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(600);
pub const CLIENT_TIMEOUT: Duration = Duration::from_secs(620);

// ---- daemon.json -------------------------------------------------------------------------------

/// `daemon.json`, in this key order. The 0.2 Python window daemon wrote the same keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub port: u16,
    pub pid: u32,
    pub app: String,
    #[serde(default)]
    pub window: bool,
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks that the process exists.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn alive(_pid: u32) -> bool {
    false
}

/// `<root>/daemon.json` if its process is alive, else None.
pub fn read_info(root: &Path) -> Option<Info> {
    let text = std::fs::read_to_string(root.join("daemon.json")).ok()?;
    let info: Info = serde_json::from_str(&text).ok()?;
    (info.port != 0 && info.pid != 0 && alive(info.pid)).then_some(info)
}

pub fn write_info(root: &Path, port: u16, app: &str, window: bool) -> io::Result<()> {
    std::fs::create_dir_all(root)?;
    let info = Info {
        port,
        pid: std::process::id(),
        app: app.to_owned(),
        window,
    };
    std::fs::write(root.join("daemon.json"), serde_json::to_string(&info)?)
}

/// Deletes `daemon.json` only if it is ours.
pub fn remove_info(root: &Path) {
    let path = root.join("daemon.json");
    let ours = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("pid").and_then(Value::as_u64))
        == Some(u64::from(std::process::id()));
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

// ---- client ------------------------------------------------------------------------------------

/// Sends one command to the daemon on `port`; Err unless an inkemu daemon answers.
pub fn post_command(port: u16, cmd: &str, args: &Map<String, Value>) -> Result<Value, String> {
    #[derive(serde::Serialize)]
    struct Body<'a> {
        cmd: &'a str,
        args: &'a Map<String, Value>,
    }
    let body = serde_json::to_string(&Body { cmd, args }).map_err(|e| e.to_string())?;
    let agent = ureq::AgentBuilder::new().timeout(CLIENT_TIMEOUT).build();
    let resp = agent
        .post(&format!("http://{HOST}:{port}/cmd"))
        .set("Content-Type", "application/json")
        .send_string(&body);
    let unreachable = |why: String| format!("cannot reach the daemon on port {port}: {why}");
    let resp = match resp {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => return Err(unreachable(transport_error(&t))),
    };
    // into_string() would refuse bodies over 10 MB
    let mut text = String::new();
    resp.into_reader()
        .read_to_string(&mut text)
        .map_err(|e| unreachable(strerror(&e)))?;
    match serde_json::from_str::<Value>(&text) {
        Ok(v) if v.as_object().is_some_and(|o| o.contains_key("ok")) => Ok(v),
        _ => Err(format!(
            "the server on port {port} did not answer like an inkemu daemon"
        )),
    }
}

/// The OS error under a ureq transport error, else its own message.
fn transport_error(t: &ureq::Transport) -> String {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(t);
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<io::Error>() {
            return strerror(io);
        }
        cause = e.source();
    }
    t.message()
        .map_or_else(|| t.kind().to_string(), str::to_owned)
}

// ---- HTTP server -------------------------------------------------------------------------------

/// How long `/poll` waits for a new snapshot version before answering with the current one.
pub const POLL_WAIT: Duration = Duration::from_secs(25);
const ROUTES: &str = "GET a page file or /poll, POST /cmd";
const JSON: &str = "application/json; charset=utf-8";

struct Call {
    cmd: String,
    args: Map<String, Value>,
    reply: Sender<String>,
}

enum Job {
    /// A CLI/MCP verb: it freezes the clock.
    Remote(Call),
    /// Input from the page: it never pauses the clock.
    Page(Call),
}

impl Job {
    fn call(self) -> Call {
        match self {
            Job::Remote(c) | Job::Page(c) => c,
        }
    }
}

/// The latest snapshot, published by the serve loop for the `/poll` threads.
struct Board {
    latest: Mutex<Option<Arc<Snapshot>>>,
    changed: Condvar,
    wait: Duration,
}

impl Board {
    fn publish(&self, snap: Arc<Snapshot>) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(snap);
        self.changed.notify_all();
    }

    /// At once unless the snapshot is version `since` of a running daemon; else after a new version or `wait`.
    fn poll(&self, since: Option<u64>) -> Option<Arc<Snapshot>> {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let (latest, _) = self
            .changed
            .wait_timeout_while(latest, self.wait, |latest| match latest {
                None => true,
                Some(snap) => !snap.stopped && Some(snap.version) == since,
            })
            .unwrap_or_else(PoisonError::into_inner);
        latest.clone()
    }
}

fn error_body(msg: &str) -> String {
    let msg = serde_json::to_string(msg).unwrap_or_default();
    format!(r#"{{"ok": false, "error": {msg}}}"#)
}

const NO_STORE: &[(&str, &str)] = &[("Cache-Control", "no-store")];
/// A foreign site must not frame the page to click Stop or tap the app.
const PAGE_FILE: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("Content-Security-Policy", "frame-ancestors 'none'"),
];

fn respond(
    req: Request,
    code: u16,
    content_type: &str,
    body: impl Into<Vec<u8>>,
    extra: &[(&str, &str)],
) {
    let field = |k: &str, v: &str| Header::from_bytes(k, v).expect("static header");
    let mut resp = Response::from_data(body)
        .with_status_code(code)
        // keep Content-Length for big replies; tiny_http would switch to chunked at 32 KiB
        .with_chunked_threshold(usize::MAX)
        .with_header(field("Content-Type", content_type));
    for (k, v) in extra {
        resp.add_header(field(k, v));
    }
    let _ = req.respond(resp);
}

fn reply(req: Request, code: u16, body: String) {
    respond(req, code, JSON, body, &[]);
}

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

/// The 403 reasons. Any web page can reach 127.0.0.1 (no-cors POST, DNS rebinding); only our own page and our
/// clients, which send no Origin, get through.
fn forbidden(req: &Request, port: u16) -> Option<&'static str> {
    let ours = |v: &str, scheme: &str| {
        v == format!("{scheme}127.0.0.1:{port}") || v == format!("{scheme}localhost:{port}")
    };
    if !header(req, "Host").is_some_and(|h| ours(h, "")) {
        return Some("bad Host header");
    }
    if header(req, "Origin").is_some_and(|o| !ours(o, "http://")) {
        return Some("cross-origin requests are not allowed");
    }
    let ct = header(req, "Content-Type").unwrap_or("");
    if *req.method() == Method::Post
        && ct.split(';').next().unwrap_or("").trim().to_lowercase() != "application/json"
    {
        return Some("Content-Type must be application/json");
    }
    None
}

/// `page`, `cmd` and `args` of a `/cmd` body.
fn parse_request(raw: &[u8]) -> Result<(bool, String, Map<String, Value>), String> {
    let v: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("the request must be a JSON object")?;
    let page = match obj.get("page") {
        None => false,
        Some(Value::Bool(page)) => *page,
        Some(_) => return Err("page must be a bool".into()),
    };
    let cmd = match obj.get("cmd") {
        None => return Err("missing 'cmd'".into()),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err("cmd must be a string".into()),
    };
    let args = match obj.get("args") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err("args must be an object".into()),
    };
    Ok((page, cmd, args))
}

/// `/poll?since=V&log=L&frame=F`; a parameter that is not an integer counts as absent.
fn poll(req: Request, board: &Board, query: &str) {
    let (mut since, mut log, mut frame) = (None, None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = v.parse::<u64>().ok();
        match k {
            "since" => since = v,
            "log" => log = v,
            "frame" => frame = v,
            _ => {}
        }
    }
    match board.poll(since) {
        Some(snap) => respond(req, 200, JSON, snap.body(log, frame), NO_STORE),
        None => reply(req, 503, error_body("the daemon is starting")),
    }
}

fn handle(mut req: Request, port: u16, jobs: Sender<Job>, board: &Board) {
    let method = req.method().clone();
    if method != Method::Get && method != Method::Post {
        return reply(req, 405, error_body(ROUTES));
    }
    if let Some(why) = forbidden(&req, port) {
        return reply(req, 403, error_body(why));
    }
    if method == Method::Get {
        let url = req.url().to_owned();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        if path == "/poll" {
            return poll(req, board, query);
        }
        return match web_assets::page_file(path) {
            Some((content_type, bytes)) => respond(req, 200, content_type, bytes, PAGE_FILE),
            None => reply(req, 404, error_body(ROUTES)),
        };
    }
    if req.url() != "/cmd" {
        return reply(req, 404, error_body(ROUTES));
    }
    let mut raw = Vec::new();
    let parsed = req
        .as_reader()
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())
        .and_then(|_| parse_request(&raw));
    let (page, cmd, args) = match parsed {
        Ok(p) => p,
        Err(e) => return reply(req, 400, error_body(&format!("bad request: {e}"))),
    };
    let (tx, rx) = mpsc::channel();
    let call = Call {
        cmd,
        args,
        reply: tx,
    };
    if jobs
        .send(if page {
            Job::Page(call)
        } else {
            Job::Remote(call)
        })
        .is_err()
    {
        return reply(req, 200, error_body("the daemon is stopping"));
    }
    match rx.recv_timeout(REPLY_TIMEOUT) {
        Ok(body) => reply(req, 200, body),
        Err(RecvTimeoutError::Timeout) => {
            reply(req, 504, error_body("the emulator did not answer in time"))
        }
        // the daemon closed with this command still queued
        Err(RecvTimeoutError::Disconnected) => {
            reply(req, 200, error_body("the daemon is stopping"))
        }
    }
}

/// HTTP front of one `Session`. HTTP threads only enqueue and read snapshots; `pump` runs commands on the
/// caller's thread.
pub struct Daemon {
    server: Arc<Server>,
    port: u16,
    window: bool,
    jobs: mpsc::Receiver<Job>,
    page: PageState,
    board: Arc<Board>,
    closing: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    accept: Option<JoinHandle<()>>,
    stopped: bool,
}

/// Hands every request to `handle` until `next` fails. tiny_http stops accepting after an `accept()` error, so a
/// failure that `close` did not cause is kept in `failed` for the serve loop.
fn accept_loop<T>(
    mut next: impl FnMut() -> io::Result<T>,
    mut handle: impl FnMut(T),
    closing: &AtomicBool,
    failed: &Mutex<Option<String>>,
) {
    loop {
        match next() {
            Ok(_) if closing.load(Ordering::SeqCst) => return,
            Ok(req) => handle(req),
            Err(e) => {
                if !closing.load(Ordering::SeqCst) {
                    *failed.lock().unwrap_or_else(|p| p.into_inner()) = Some(strerror(&e));
                }
                return;
            }
        }
    }
}

impl Daemon {
    /// `window`: real time runs on the clock (`inkemu window`).
    pub fn new(port: u16, window: bool) -> Result<Daemon, String> {
        Daemon::open(port, window, POLL_WAIT)
    }

    fn open(port: u16, window: bool, poll_wait: Duration) -> Result<Daemon, String> {
        let server = Server::http((HOST, port)).map_err(|e| {
            let why = match e.downcast_ref::<io::Error>() {
                Some(io) => strerror(io),
                None => e.to_string(),
            };
            format!(
                "cannot listen on {HOST}:{port}: {why} (is another inkemu daemon running? try --port)"
            )
        })?;
        let server = Arc::new(server);
        let port = server
            .server_addr()
            .to_ip()
            .map_or(port, |addr| addr.port());
        let (tx, jobs) = mpsc::channel::<Job>();
        let board = Arc::new(Board {
            latest: Mutex::new(None),
            changed: Condvar::new(),
            wait: poll_wait,
        });
        let closing = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let accept = {
            let (server, board, closing, failed) = (
                server.clone(),
                board.clone(),
                closing.clone(),
                failed.clone(),
            );
            thread::Builder::new()
                .name("inkemu-http".into())
                .spawn(move || {
                    let handle_one = |req| {
                        let (tx, board) = (tx.clone(), board.clone());
                        thread::spawn(move || handle(req, port, tx, &board));
                    };
                    accept_loop(|| server.recv(), handle_one, &closing, &failed);
                })
                .map_err(|e| format!("cannot start the HTTP thread: {e}"))?
        };
        Ok(Daemon {
            server,
            port,
            window,
            jobs,
            page: PageState::new(window, Instant::now()),
            board,
            closing,
            failed,
            accept: Some(accept),
            stopped: false,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// Why the HTTP server stopped accepting requests, if it did.
    pub fn failure(&self) -> Option<String> {
        self.failed
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Runs every queued command on this thread, lets real time pass and publishes what changed for `/poll`;
    /// returns how many commands ran.
    pub fn pump(&mut self, s: &mut Session) -> usize {
        fn encode(v: &impl Serialize) -> String {
            serde_json::to_string(v)
                .unwrap_or_else(|e| error_body(&format!("cannot encode the reply: {e}")))
        }
        let mut n = 0;
        while let Ok(job) = self.jobs.try_recv() {
            n += 1;
            // a fresh `now` per job: a stale one after a slow command would fast-forward an unpause
            let (call, body) = match job {
                Job::Remote(c) => {
                    let result = self.page.remote(s, &c.cmd, &c.args, Instant::now());
                    if c.cmd == "stop" && result.ok {
                        self.stopped = true;
                    }
                    let body = encode(&result);
                    (c, body)
                }
                Job::Page(c) => {
                    let reply = self.page.page(s, &c.cmd, &c.args, Instant::now());
                    self.stopped |= reply.stop;
                    let body = encode(&reply);
                    (c, body)
                }
            };
            let _ = call.reply.send(body);
        }
        self.page.tick(s, Instant::now());
        self.publish(s, false);
        n
    }

    /// Hands a new snapshot to `/poll`, if anything the page shows changed; with `stopped` there always is one.
    fn publish(&mut self, s: &Session, stopped: bool) {
        if let Some(snap) = self.page.snapshot(s, stopped) {
            self.board.publish(snap);
        }
    }

    /// Stops accepting requests and answers every still-queued command.
    pub fn close(mut self) {
        self.closing.store(true, Ordering::SeqCst);
        self.server.unblock();
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        while let Ok(job) = self.jobs.try_recv() {
            let _ = job.call().reply.send(error_body("the daemon is stopping"));
        }
    }
}

/// The OS text of an error, without Rust's " (os error N)" suffix.
fn strerror(e: &io::Error) -> String {
    let s = e.to_string();
    match (e.raw_os_error(), s.rfind(" (os error ")) {
        (Some(_), Some(i)) => s[..i].to_owned(),
        _ => s,
    }
}

// ---- serve -------------------------------------------------------------------------------------

static SIGNALLED: AtomicBool = AtomicBool::new(false);

/// Ctrl-C, a `kill` and a closed terminal all end the daemon through `on_leave` and the state save.
#[cfg(unix)]
const STOP_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    SIGNALLED.store(true, Ordering::SeqCst);
}

/// Sets `SIGNALLED` on the stop signals and puts the previous handlers back on drop. Inside the Python process
/// Python's own handler never runs while Rust loops, so the flag is the only way out.
struct SignalGuard {
    #[cfg(unix)]
    previous: Vec<(libc::c_int, libc::sigaction)>,
}

impl SignalGuard {
    #[cfg(unix)]
    fn install() -> SignalGuard {
        SIGNALLED.store(false, Ordering::SeqCst);
        let mut previous = Vec::new();
        // SAFETY: plain sigaction calls on zeroed structs; the handler only stores an atomic.
        unsafe {
            let mut new: libc::sigaction = std::mem::zeroed();
            new.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            libc::sigemptyset(&mut new.sa_mask);
            for sig in STOP_SIGNALS {
                let mut old: libc::sigaction = std::mem::zeroed();
                libc::sigaction(sig, std::ptr::null(), &mut old);
                // under nohup SIGHUP stays ignored; SIGINT is caught even when ignored, as before
                if old.sa_sigaction == libc::SIG_IGN && sig != libc::SIGINT {
                    continue;
                }
                libc::sigaction(sig, &new, std::ptr::null_mut());
                previous.push((sig, old));
            }
        }
        SignalGuard { previous }
    }

    #[cfg(not(unix))]
    fn install() -> SignalGuard {
        SignalGuard {}
    }
}

impl Drop for SignalGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        for (sig, old) in &self.previous {
            // SAFETY: restores an action `install` replaced.
            unsafe {
                libc::sigaction(*sig, old, std::ptr::null_mut());
            }
        }
    }
}

/// Runs the daemon until `stop` (remote or from the page), Ctrl-C or a failure of the HTTP server. `window`: real
/// time runs on the clock. `ready` gets the port once `daemon.json` is written.
pub fn serve(
    s: &mut Session,
    port: u16,
    window: bool,
    ready: impl FnOnce(u16),
) -> Result<(), String> {
    let d = Daemon::new(port, window)?;
    let _guard = SignalGuard::install();
    serve_on(s, d, &paths::state_root(), ready)
}

fn serve_on(
    s: &mut Session,
    mut d: Daemon,
    root: &Path,
    ready: impl FnOnce(u16),
) -> Result<(), String> {
    d.publish(s, false);
    if let Err(e) = write_info(root, d.port(), &s.status().app_id, d.window) {
        d.publish(s, true);
        d.close();
        return Err(format!("cannot write daemon.json: {e}"));
    }
    ready(d.port());
    let failure = loop {
        if let Some(e) = d.failure() {
            break Some(e);
        }
        if d.stopped() || SIGNALLED.load(Ordering::SeqCst) {
            break None;
        }
        d.pump(s);
        thread::sleep(Duration::from_millis(20));
    };
    d.publish(s, true);
    s.leave();
    remove_info(root);
    d.close();
    match failure {
        Some(e) => Err(format!("the HTTP server stopped: {e}")),
        None => Ok(()),
    }
}

/// The serve loops that must not see another test's stop signal.
#[cfg(test)]
pub(crate) static SERVE_LOOP: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionOptions;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn hello(tmp: &Path) -> Session {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello");
        let opts = SessionOptions {
            state_dir: Some(tmp.join("state")),
            fixtures_dir: Some(tmp.join("fixtures")),
            secrets_file: Some(tmp.join("secrets.json")),
            start_time: Some("2026-11-20T09:00:00".into()),
            ..SessionOptions::default()
        };
        Session::open(&app, opts).unwrap()
    }

    /// One HTTP request over a raw socket; `headers` replace the defaults when their name matches. Status, the
    /// lowercased head and the body.
    fn request(
        port: u16,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, String, Vec<u8>) {
        try_request(port, method, path, headers, body).unwrap()
    }

    /// [`request`] that gives an error when the server is gone or closes without an answer.
    fn try_request(
        port: u16,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> io::Result<(u16, String, Vec<u8>)> {
        let mut hs: Vec<(String, String)> = vec![
            ("Host".into(), format!("127.0.0.1:{port}")),
            ("Content-Type".into(), "application/json".into()),
        ];
        for (k, v) in headers {
            hs.retain(|(n, _)| !n.eq_ignore_ascii_case(k));
            if !v.is_empty() {
                hs.push((k.to_string(), v.to_string()));
            }
        }
        let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for (k, v) in &hs {
            req += &format!("{k}: {v}\r\n");
        }
        req += &format!("Content-Length: {}\r\n\r\n", body.len());
        let mut c = TcpStream::connect((HOST, port))?;
        c.write_all(req.as_bytes())?;
        c.write_all(body)?;
        let mut out = Vec::new();
        c.read_to_end(&mut out)?;
        let split = out
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| io::Error::other("no answer"))?;
        let head = String::from_utf8(out[..split].to_vec())
            .unwrap()
            .to_lowercase();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        assert!(head.contains("content-length: "), "{head}");
        assert!(!head.contains("access-control-"), "{head}");
        Ok((status, head, out[split + 4..].to_vec()))
    }

    /// [`request`] that expects a JSON answer.
    fn raw(
        port: u16,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, Value) {
        let (status, head, body) = request(port, method, path, headers, body);
        assert!(
            head.contains("content-type: application/json; charset=utf-8"),
            "{head}"
        );
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// `GET /poll` with `query`; the body and how long it took.
    fn poll(port: u16, query: &str) -> (Value, Duration) {
        let t0 = Instant::now();
        let (status, head, body) = request(port, "GET", &format!("/poll{query}"), &[], b"");
        assert_eq!(status, 200);
        assert!(
            head.contains("content-type: application/json; charset=utf-8"),
            "{head}"
        );
        assert!(head.contains("cache-control: no-store"), "{head}");
        (serde_json::from_slice(&body).unwrap(), t0.elapsed())
    }

    fn post(port: u16, body: &str) -> (u16, Value) {
        raw(port, "POST", "/cmd", &[], body.as_bytes())
    }

    /// Runs `f` on a thread while this one pumps the daemon.
    fn pumping<T: Send + 'static>(
        d: &mut Daemon,
        s: &mut Session,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let h = thread::spawn(f);
        while !h.is_finished() {
            d.pump(s);
            thread::sleep(Duration::from_millis(5));
        }
        h.join().unwrap()
    }

    fn texts(v: &Value) -> String {
        v["texts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["text"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn daemon_json_text_and_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("nested/root");
        write_info(&root, 1234, "hello", false).unwrap();
        let text = std::fs::read_to_string(root.join("daemon.json")).unwrap();
        assert_eq!(
            text,
            format!(
                r#"{{"port":1234,"pid":{},"app":"hello","window":false}}"#,
                std::process::id()
            )
        );
        let info = read_info(&root).unwrap();
        assert_eq!(
            info,
            Info {
                port: 1234,
                pid: std::process::id(),
                app: "hello".into(),
                window: false
            }
        );
        remove_info(&root);
        assert!(read_info(&root).is_none());
    }

    #[test]
    fn read_info_rejects_missing_garbage_zero_port_untyped_values_and_dead_pid() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let me = std::process::id();
        assert!(read_info(root).is_none());
        let put = |t: &str| std::fs::write(root.join("daemon.json"), t).unwrap();
        for bad in [
            "garbage".to_string(),
            "[]".into(),
            r#"{"pid": 1}"#.into(),
            format!(r#"{{"port": 0, "pid": {me}}}"#),
            r#"{"port": 5, "pid": 0}"#.into(),
            r#"{"port": 5, "pid": -3}"#.into(),
            r#"{"port": 5, "pid": 4194999}"#.into(),
            format!(r#"{{"port": null, "pid": {me}, "app": "a"}}"#),
            format!(r#"{{"port": "77", "pid": {me}, "app": "a"}}"#),
            format!(r#"{{"port": 77, "pid": "{me}", "app": "a"}}"#),
            format!(r#"{{"port": 77.0, "pid": {me}, "app": "a"}}"#),
            format!(r#"{{"port": 70000, "pid": {me}, "app": "a"}}"#),
            format!(r#"{{"port": 77, "pid": {me}}}"#),
            format!(r#"{{"port": 77, "pid": {me}, "app": 1}}"#),
            format!(r#"{{"port": 77, "pid": {me}, "app": "a", "window": "yes"}}"#),
        ] {
            put(&bad);
            assert!(read_info(root).is_none(), "{bad}");
        }
        // the 0.2 Python window daemon's spacing, and keys we do not know
        put(&format!(
            r#"{{"port": 77, "pid": {me}, "app": "a", "window": true, "extra": 1}}"#
        ));
        assert_eq!(
            read_info(root),
            Some(Info {
                port: 77,
                pid: me,
                app: "a".into(),
                window: true
            })
        );
        put(&format!(r#"{{"port": 77, "pid": {me}, "app": "a"}}"#));
        assert!(read_info(root).is_some_and(|i| !i.window));
    }

    #[test]
    fn remove_info_keeps_a_foreign_file() {
        let tmp = tempfile::tempdir().unwrap();
        let other = std::process::id() + 1;
        std::fs::write(
            tmp.path().join("daemon.json"),
            format!(r#"{{"port": 5, "pid": {other}}}"#),
        )
        .unwrap();
        remove_info(tmp.path());
        assert!(tmp.path().join("daemon.json").exists());
        remove_info(&tmp.path().join("missing"));
    }

    #[test]
    fn tap_text_round_trip_over_http() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        assert_ne!(port, 0);
        let (code, v) = pumping(&mut d, &mut s, move || {
            post(port, r#"{"cmd": "tap-text", "args": {"text": "Tap me"}}"#)
        });
        assert_eq!(code, 200);
        assert_eq!(v["ok"], json!(true));
        assert_eq!(v["status"]["paused"], json!(true));
        assert!(texts(&v).contains("Taps: 1"), "{v}");
        // `localhost` and null args are accepted
        let (code, v) = pumping(&mut d, &mut s, move || {
            raw(
                port,
                "POST",
                "/cmd",
                &[("Host", &format!("localhost:{port}"))],
                br#"{"cmd": "state", "args": null}"#,
            )
        });
        assert_eq!((code, &v["ok"]), (200, &json!(true)));
        // the client agrees
        let r = pumping(&mut d, &mut s, move || {
            post_command(port, "state", &Map::new())
        });
        assert_eq!(r.unwrap()["ok"], json!(true));
        d.close();
    }

    #[test]
    fn rejected_requests_never_reach_the_session() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        let ok_body: &[u8] = br#"{"cmd": "state"}"#;
        let none = || -> Vec<(&str, String)> { vec![] };
        let one = |k, v: String| vec![(k, v)];
        #[allow(clippy::type_complexity)]
        let cases: Vec<(u16, &str, (&str, &str, Vec<(&str, String)>, &[u8]))> = vec![
            (
                405,
                ROUTES,
                (
                    "PUT",
                    "/cmd",
                    vec![
                        ("Origin", "http://evil.example".into()),
                        ("Content-Type", "text/plain".into()),
                    ],
                    b"",
                ),
            ),
            (405, ROUTES, ("DELETE", "/other", none(), b"")),
            (405, ROUTES, ("OPTIONS", "/cmd", none(), b"")),
            (405, ROUTES, ("PATCH", "/", none(), b"")),
            (
                403,
                "bad Host header",
                (
                    "POST",
                    "/cmd",
                    one("Host", format!("evil.example:{port}")),
                    ok_body,
                ),
            ),
            (
                403,
                "bad Host header",
                ("POST", "/cmd", one("Host", "127.0.0.1:1".into()), ok_body),
            ),
            // DNS rebinding must not read the screen either
            (
                403,
                "bad Host header",
                ("GET", "/", one("Host", format!("evil.example:{port}")), b""),
            ),
            (
                403,
                "bad Host header",
                ("GET", "/poll", one("Host", "127.0.0.1".into()), b""),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                (
                    "POST",
                    "/cmd",
                    one("Origin", "http://evil.example".into()),
                    ok_body,
                ),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                ("POST", "/cmd", one("Origin", "null".into()), ok_body),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                ("GET", "/", one("Origin", "http://evil.example".into()), b""),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                (
                    "GET",
                    "/poll",
                    one("Origin", "http://127.0.0.1:1".into()),
                    b"",
                ),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                (
                    "POST",
                    "/cmd",
                    one("Origin", format!("https://127.0.0.1:{port}")),
                    ok_body,
                ),
            ),
            (
                403,
                "cross-origin requests are not allowed",
                (
                    "POST",
                    "/cmd",
                    one("Origin", format!("http://localhost:{port}/")),
                    ok_body,
                ),
            ),
            (
                403,
                "Content-Type must be application/json",
                (
                    "POST",
                    "/cmd",
                    one("Content-Type", "text/plain".into()),
                    ok_body,
                ),
            ),
            (
                403,
                "Content-Type must be application/json",
                ("POST", "/cmd", one("Content-Type", String::new()), ok_body),
            ),
            (404, ROUTES, ("GET", "/cmd", none(), b"")),
            (404, ROUTES, ("GET", "/nope", none(), b"")),
            (404, ROUTES, ("GET", "/package.json", none(), b"")),
            (404, ROUTES, ("GET", "/js/protocol.md", none(), b"")),
            (404, ROUTES, ("GET", "/vendor/README", none(), b"")),
            (404, ROUTES, ("GET", "/vendor/fflate.LICENSE", none(), b"")),
            (404, ROUTES, ("GET", "/tests/core.test.mjs", none(), b"")),
            (404, ROUTES, ("POST", "/other", none(), ok_body)),
            (404, ROUTES, ("POST", "/cmd?x=1", none(), ok_body)),
            (404, ROUTES, ("POST", "/", none(), ok_body)),
            (404, ROUTES, ("POST", "/poll", none(), ok_body)),
        ];
        for (code, msg, (method, path, hs, body)) in cases {
            let hs: Vec<(&str, &str)> = hs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let (c, v) = raw(port, method, path, &hs, body);
            assert_eq!(
                (c, v["ok"].clone(), v["error"].as_str()),
                (code, json!(false), Some(msg)),
                "{method} {path}"
            );
        }
        // media type parameters and case are fine
        let h = thread::spawn(move || {
            raw(
                port,
                "POST",
                "/cmd",
                &[("Content-Type", "Application/JSON ; charset=utf-8")],
                b"[]",
            )
        });
        assert_eq!(h.join().unwrap().0, 400);
        for body in [
            "not json",
            r#"{"cmd": 1}"#,
            "{}",
            "[]",
            r#""state""#,
            "null",
            "",
        ] {
            let (c, v) = post(port, body);
            assert_eq!((c, v["ok"].clone()), (400, json!(false)), "{body}");
            assert!(
                v["error"].as_str().unwrap().starts_with("bad request: "),
                "{v}"
            );
        }
        for page in ["1", r#""true""#, "null", "{}"] {
            let body = format!(r#"{{"page": {page}, "cmd": "stop"}}"#);
            let (c, v) = post(port, &body);
            assert_eq!(
                (c, v),
                (
                    400,
                    json!({"ok": false, "error": "bad request: page must be a bool"})
                ),
                "{page}"
            );
        }
        for args in ["[]", r#""""#, "0", "false", "[1]", r#""x""#] {
            let body = format!(r#"{{"cmd": "state", "args": {args}}}"#);
            let (c, v) = post(port, &body);
            assert_eq!(
                (c, v),
                (
                    400,
                    json!({"ok": false, "error": "bad request: args must be an object"})
                ),
                "{args}"
            );
        }
        assert_eq!(d.pump(&mut s), 0);
        assert!(!s.status().paused && !d.stopped());
        d.close();
    }

    #[test]
    fn big_replies_keep_content_length() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        for i in 0..2000 {
            s.log_line(&format!("line {i} {}", "x".repeat(40)));
        }
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        let head = pumping(&mut d, &mut s, move || {
            let body = br#"{"cmd": "log"}"#;
            let req = format!(
                "POST /cmd HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let mut c = TcpStream::connect((HOST, port)).unwrap();
            c.write_all(req.as_bytes()).unwrap();
            c.write_all(body).unwrap();
            let mut out = Vec::new();
            c.read_to_end(&mut out).unwrap();
            String::from_utf8(out).unwrap()
        });
        let (h, body) = head.split_once("\r\n\r\n").unwrap();
        let h = h.to_lowercase();
        assert!(body.len() > 32768, "{}", body.len());
        assert!(
            h.contains(&format!("content-length: {}", body.len())),
            "{h}"
        );
        assert!(!h.contains("transfer-encoding"), "{h}");
        d.close();
    }

    #[test]
    fn stop_sets_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        assert!(!d.stopped());
        let (_, v) = pumping(&mut d, &mut s, move || post(port, r#"{"cmd": "nope"}"#));
        assert_eq!(v["ok"], json!(false));
        assert!(!d.stopped(), "a failed stop must not stop");
        let (_, v) = pumping(&mut d, &mut s, move || {
            post(port, r#"{"cmd": "stop", "args": {"x": 1}}"#)
        });
        assert_eq!(v["ok"], json!(false));
        assert!(!d.stopped(), "a stop that fails must not stop");
        let (code, v) = pumping(&mut d, &mut s, move || post(port, r#"{"cmd": "stop"}"#));
        assert_eq!((code, &v["ok"]), (200, &json!(true)));
        assert!(d.stopped());
        d.close();
    }

    #[test]
    fn close_answers_queued_commands() {
        let d = Daemon::new(0, false).unwrap();
        let port = d.port();
        let h = thread::spawn(move || post_command(port, "state", &Map::new()));
        thread::sleep(Duration::from_millis(400));
        d.close();
        let r = h.join().unwrap().unwrap();
        assert_eq!(r, json!({"ok": false, "error": "the daemon is stopping"}));
        let err = post_command(port, "state", &Map::new()).unwrap_err();
        assert_eq!(
            err,
            format!("cannot reach the daemon on port {port}: Connection refused")
        );
    }

    #[test]
    fn accept_loop_keeps_an_accept_error_unless_closing() {
        let closing = AtomicBool::new(false);
        let failed = Mutex::new(None);
        let mut handled = Vec::new();
        let mut queue = vec![
            Err(io::Error::from_raw_os_error(libc::EMFILE)),
            Ok(2),
            Ok(1),
        ];
        accept_loop(
            || queue.pop().unwrap(),
            |n| handled.push(n),
            &closing,
            &failed,
        );
        assert_eq!(handled, [1, 2]);
        assert_eq!(
            failed.lock().unwrap().as_deref(),
            Some("Too many open files")
        );
        // the error `close` causes with unblock() is not a failure
        let failed = Mutex::new(None);
        closing.store(true, Ordering::SeqCst);
        let mut queue = vec![Err(io::Error::other("thread unblocked"))];
        accept_loop(|| queue.pop().unwrap(), |_: ()| {}, &closing, &failed);
        assert!(failed.lock().unwrap().is_none());
    }

    #[test]
    fn serve_ends_with_an_error_when_the_http_server_stops() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let mut s = hello(tmp.path());
        let d = Daemon::new(0, false).unwrap();
        *d.failed.lock().unwrap() = Some("Too many open files".into());
        let r = serve_on(&mut s, d, &root, |_| {});
        assert_eq!(
            r,
            Err("the HTTP server stopped: Too many open files".into())
        );
        assert!(!root.join("daemon.json").exists());
    }

    #[test]
    fn a_port_in_use_is_reported() {
        let d = Daemon::new(0, false).unwrap();
        let err = Daemon::new(d.port(), false).err().unwrap();
        assert!(
            err.starts_with(&format!("cannot listen on 127.0.0.1:{}: ", d.port()))
                && err.ends_with(" (is another inkemu daemon running? try --port)")
                && !err.contains("os error"),
            "{err}"
        );
        d.close();
    }

    #[test]
    fn post_command_rejects_servers_that_are_not_inkemu() {
        for body in ["<html>hi</html>", r#"{"no": "ok"}"#, "[1]"] {
            let l = TcpListener::bind((HOST, 0)).unwrap();
            let port = l.local_addr().unwrap().port();
            let h = thread::spawn(move || {
                let (mut c, _) = l.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = c.read(&mut buf);
                let _ = write!(
                    c,
                    "HTTP/1.1 500 Oops\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                // closing first can fail the client's socket setup on macOS
                let _ = c.read(&mut buf);
            });
            let err = post_command(port, "state", &Map::new()).unwrap_err();
            assert_eq!(
                err,
                format!("the server on port {port} did not answer like an inkemu daemon"),
                "{body}"
            );
            h.join().unwrap();
        }
    }

    #[test]
    fn post_command_reads_error_status_bodies() {
        let l = TcpListener::bind((HOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let h = thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf);
            let body = r#"{"ok": false, "error": "x"}"#;
            let _ = write!(
                c,
                "HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = c.read(&mut buf);
        });
        let v = post_command(port, "state", &Map::new()).unwrap();
        assert_eq!(v["error"], json!("x"));
        h.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn serve_stops_on_sigint_and_cleans_up() {
        let _one = SERVE_LOOP.lock().unwrap_or_else(PoisonError::into_inner);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        std::env::set_var("INKEMU_STATE_ROOT", &root);
        let mut s = hello(tmp.path());
        let watch = root.clone();
        let h = thread::spawn(move || {
            while read_info(&watch).is_none() {
                thread::sleep(Duration::from_millis(5));
            }
            let info = read_info(&watch).unwrap();
            // a command is served while the loop runs; the kill must happen whatever this returns
            let r = post_command(info.port, "state", &Map::new());
            // SAFETY: the handler is installed before daemon.json appears
            unsafe { libc::kill(libc::getpid(), libc::SIGINT) };
            (info.app, r.is_ok())
        });
        let served = serve(&mut s, 0, false, |_| {});
        std::env::remove_var("INKEMU_STATE_ROOT");
        let (app, replied) = h.join().unwrap();
        served.unwrap();
        assert_eq!((app.as_str(), replied), ("hello", true));
        assert!(!root.join("daemon.json").exists());
    }

    const TAP_ME: (i32, i32) = (240, 600);

    fn page_post(port: u16, cmd: &str, args: Value) -> Value {
        let body = json!({"page": true, "cmd": cmd, "args": args}).to_string();
        let (code, v) = post(port, &body);
        assert_eq!(code, 200);
        v
    }

    #[test]
    fn get_serves_the_marked_page_and_every_page_file() {
        let d = Daemon::new(0, false).unwrap();
        let port = d.port();
        let index = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/index.html"),
        )
        .unwrap();
        let marked = index.replacen(
            r#"<html lang="en">"#,
            r#"<html lang="en" data-backend="daemon">"#,
            1,
        );
        assert_ne!(marked, index);
        let localhost = format!("localhost:{port}");
        for (path, hs) in [
            ("/", vec![]),
            ("/index.html", vec![]),
            // our clients' Host, our own Origin, and no Content-Type check on GET
            (
                "/",
                vec![("Host", localhost.as_str()), ("Content-Type", "")],
            ),
            ("/?x=1", vec![("Content-Type", "text/plain")]),
        ] {
            let (code, head, body) = request(port, "GET", path, &hs, b"");
            assert_eq!(code, 200, "{path}");
            assert!(
                head.contains("content-type: text/html; charset=utf-8"),
                "{head}"
            );
            assert!(head.contains("cache-control: no-store"), "{head}");
            assert!(
                head.contains("content-security-policy: frame-ancestors 'none'\r\n"),
                "{head}"
            );
            assert_eq!(String::from_utf8(body).unwrap(), marked, "{path}");
        }
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        for name in web_assets::names().filter(|n| *n != "index.html") {
            let ct = if name.ends_with(".css") {
                "text/css; charset=utf-8"
            } else {
                "text/javascript; charset=utf-8"
            };
            for path in [format!("/{name}"), format!("/{name}?v=1")] {
                let origin = format!("http://127.0.0.1:{port}");
                let (code, head, body) = request(port, "GET", &path, &[("Origin", &origin)], b"");
                assert_eq!(code, 200, "{path}");
                assert!(head.contains(&format!("content-type: {ct}")), "{head}");
                assert!(head.contains("cache-control: no-store"), "{head}");
                assert!(
                    head.contains("content-security-policy: frame-ancestors 'none'"),
                    "{head}"
                );
                assert_eq!(body, std::fs::read(web.join(name)).unwrap(), "{path}");
            }
        }
        d.close();
    }

    #[test]
    fn own_origin_may_post() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        for origin in [
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
        ] {
            let (code, v) = pumping(&mut d, &mut s, move || {
                raw(
                    port,
                    "POST",
                    "/cmd",
                    &[("Origin", &origin)],
                    br#"{"cmd": "state"}"#,
                )
            });
            assert_eq!((code, &v["ok"]), (200, &json!(true)));
        }
        d.close();
    }

    #[test]
    fn page_input_does_not_freeze_a_remote_command_does_and_resume_unfreezes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let mut d = Daemon::new(0, false).unwrap();
        let port = d.port();
        d.pump(&mut s);
        let state = move || poll(port, "").0;
        let v = pumping(&mut d, &mut s, state);
        assert_eq!((&v["frozen"], &v["window"]), (&json!(false), &json!(false)));
        let (x, y) = TAP_ME;
        let replies = pumping(&mut d, &mut s, move || {
            ["down", "up"]
                .map(|phase| page_post(port, "pointer", json!({"phase": phase, "x": x, "y": y})))
        });
        assert_eq!(
            replies,
            [
                json!({"ok": true, "error": null}),
                json!({"ok": true, "error": null})
            ]
        );
        let v = pumping(&mut d, &mut s, state);
        assert_eq!(
            (&v["frozen"], &v["status"]["paused"]),
            (&json!(false), &json!(false))
        );
        assert!(texts(&v).contains("Taps: 1"), "{v}");
        let r = pumping(&mut d, &mut s, move || page_post(port, "jump", json!({})));
        assert_eq!(
            r,
            json!({"ok": false, "error": "unknown page command \"jump\""})
        );
        // `"page": false` is a remote command
        let (_, r) = pumping(&mut d, &mut s, move || {
            post(port, r#"{"page": false, "cmd": "state"}"#)
        });
        assert_eq!(r["status"]["paused"], json!(true));
        let v = pumping(&mut d, &mut s, state);
        assert_eq!(
            (&v["frozen"], &v["status"]["paused"]),
            (&json!(true), &json!(true))
        );
        pumping(&mut d, &mut s, move || post(port, r#"{"cmd": "resume"}"#));
        let v = pumping(&mut d, &mut s, state);
        assert_eq!(
            (&v["frozen"], &v["status"]["paused"]),
            (&json!(false), &json!(false))
        );
        assert!(!d.stopped());
        let r = pumping(&mut d, &mut s, move || page_post(port, "stop", json!({})));
        assert_eq!(r, json!({"ok": true, "error": null}));
        assert!(d.stopped());
        d.close();
    }

    #[test]
    fn poll_answers_a_new_version_at_once_and_waits_on_an_unchanged_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let wait = Duration::from_secs(2);
        let at_once = Duration::from_millis(1000);
        let mut d = Daemon::open(0, false, wait).unwrap();
        let port = d.port();
        d.pump(&mut s);
        let (v, took) = poll(port, "");
        assert!(took < at_once, "{took:?}");
        let version = v["version"].as_u64().unwrap();
        assert_eq!(v["stopped"], json!(false));
        assert!(v["frame"]["bits"].is_string(), "{v}");
        let seq = v["frame"]["seq"].as_u64().unwrap();
        let log_next = v["log_next"].as_u64().unwrap();
        for q in [
            format!("?since={}", version - 1),
            "?since=x&log=&frame=-1".into(),
        ] {
            let (v, took) = poll(port, &q);
            assert!(took < at_once, "{q} {took:?}");
            assert_eq!(v["version"], json!(version), "{q}");
        }
        let (v, took) = poll(
            port,
            &format!("?since={version}&log={log_next}&frame={seq}&other=1"),
        );
        assert!(took >= wait, "{took:?}");
        assert_eq!(v["version"], json!(version));
        assert_eq!((&v["frame"], &v["log"]), (&json!(null), &json!([])));
        d.close();
    }

    #[test]
    fn poll_wakes_on_a_new_version() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = hello(tmp.path());
        let wait = Duration::from_secs(20);
        let mut d = Daemon::open(0, false, wait).unwrap();
        let port = d.port();
        d.pump(&mut s);
        let version = poll(port, "").0["version"].as_u64().unwrap();
        let waiting = thread::spawn(move || poll(port, &format!("?since={version}")));
        thread::sleep(Duration::from_millis(200));
        let (x, y) = TAP_ME;
        pumping(&mut d, &mut s, move || {
            page_post(port, "pointer", json!({"phase": "down", "x": x, "y": y}));
            page_post(port, "pointer", json!({"phase": "up", "x": x, "y": y}))
        });
        let (v, took) = waiting.join().unwrap();
        assert!(took < Duration::from_secs(5), "{took:?}");
        assert!(v["version"].as_u64().unwrap() > version, "{v}");
        assert!(texts(&v).contains("Taps: 1"), "{v}");
        d.close();
    }

    #[test]
    fn poll_has_a_snapshot_as_soon_as_daemon_json_appears() {
        let _one = SERVE_LOOP.lock().unwrap_or_else(PoisonError::into_inner);
        SIGNALLED.store(false, Ordering::SeqCst);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let mut s = hello(tmp.path());
        // no wait: a poll before the first snapshot would get the 503 at once
        let d = Daemon::open(0, false, Duration::ZERO).unwrap();
        let watch = root.clone();
        let h = thread::spawn(move || {
            let info = loop {
                match read_info(&watch) {
                    Some(info) => break info,
                    None => thread::sleep(Duration::from_millis(1)),
                }
            };
            let polled = std::panic::catch_unwind(|| {
                let (code, _, body) = request(info.port, "GET", "/poll", &[], b"");
                (code, serde_json::from_slice::<Value>(&body).ok())
            });
            // the loop must stop whatever the poll gave
            let stopped = post_command(info.port, "stop", &Map::new());
            (polled, stopped.is_ok())
        });
        serve_on(&mut s, d, &root, |_| {}).unwrap();
        let (polled, stopped) = h.join().unwrap();
        let (code, v) = polled.unwrap();
        assert_eq!((code, stopped), (200, true));
        assert_eq!(v.unwrap()["version"], json!(1));
    }

    #[test]
    fn window_daemon_runs_real_time_and_stop_wakes_the_poll() {
        let _one = SERVE_LOOP.lock().unwrap_or_else(PoisonError::into_inner);
        SIGNALLED.store(false, Ordering::SeqCst);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let mut s = hello(tmp.path());
        let start = s.core().clock_ms();
        let d = Daemon::open(0, true, Duration::from_secs(20)).unwrap();
        let watch = root.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let h = thread::spawn(move || {
            let port = ready_rx.recv().unwrap();
            let info = read_info(&watch).unwrap();
            let (v, _) = poll(port, "");
            let version = v["version"].as_u64().unwrap();
            let stop_sent = Arc::new(AtomicBool::new(false));
            let sent = stop_sent.clone();
            // real time may bump the version just before the stop, and the next poll may find the server
            // closed; it must not have closed before the stop
            let waiting = thread::spawn(move || {
                let mut since = version;
                loop {
                    let t0 = Instant::now();
                    let q = format!("/poll?since={since}");
                    let Ok((_, _, body)) = try_request(port, "GET", &q, &[], b"") else {
                        assert!(
                            sent.load(Ordering::SeqCst),
                            "the server went away before the stop"
                        );
                        return None;
                    };
                    let v: Value = serde_json::from_slice(&body).unwrap();
                    if v["stopped"] == json!(true) {
                        return Some(t0.elapsed());
                    }
                    since = v["version"].as_u64().unwrap();
                }
            });
            thread::sleep(Duration::from_millis(300));
            stop_sent.store(true, Ordering::SeqCst);
            let stop = page_post(port, "stop", json!({}));
            (info, v, stop, waiting.join().unwrap())
        });
        serve_on(&mut s, d, &root, |port| ready_tx.send(port).unwrap()).unwrap();
        let (info, first, stop, took) = h.join().unwrap();
        assert!(info.window && info.port != 0, "{info:?}");
        assert_eq!(
            (&first["window"], &first["stopped"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(stop, json!({"ok": true, "error": null}));
        // the stopped answer came well within the 20 s wait, unless the poll lost the race with the close
        if let Some(took) = took {
            assert!(took < Duration::from_secs(5), "{took:?}");
        }
        assert!(!root.join("daemon.json").exists());
        assert!(s.core().clock_ms() - start >= 200, "real time did not pass");
    }
}
