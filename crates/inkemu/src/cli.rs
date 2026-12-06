//! The `inkemu` command line: the parser and the client of the daemon.
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::parser::ValueSource;
use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::command::{self, Reply, RunError};
use crate::daemon::{self, DEFAULT_PORT};
use crate::{paths, Session, SessionOptions};

const NO_DAEMON: &str =
    "no daemon running here; start one with `inkemu serve APP` or `inkemu window APP`";

fn common(c: Command) -> Command {
    c.arg(
        Arg::new("app")
            .required(true)
            .help("app directory with manifest.json"),
    )
    .arg(
        Arg::new("net")
            .long("net")
            .value_parser(["replay", "record", "live"])
            .default_value("replay"),
    )
    .arg(
        Arg::new("fresh")
            .long("fresh")
            .action(ArgAction::SetTrue)
            .help("start from an empty state"),
    )
    .arg(
        Arg::new("time")
            .long("time")
            .help("virtual start time, ISO 8601"),
    )
    .arg(
        Arg::new("state")
            .long("state")
            .help("state directory (default: .emu/<app_id>)"),
    )
    .arg(
        Arg::new("fixtures")
            .long("fixtures")
            .help("fixtures directory (default: tests/fixtures/<app_id>)"),
    )
}

fn daemon_port() -> Arg {
    Arg::new("port")
        .long("port")
        .value_parser(clap::value_parser!(u16))
        .default_value(DEFAULT_PORT.to_string())
        .help("daemon port")
}

fn parser() -> Command {
    let mut cmd = Command::new("inkemu")
        .about("Emulator of Xteink X4 Pro InkApp Lua apps")
        .subcommand_required(true)
        .arg_required_else_help(false)
        .disable_help_subcommand(true)
        .disable_version_flag(true);
    cmd = cmd
        .subcommand(
            common(
                Command::new("window")
                    .about("open the emulator in the browser with the command daemon"),
            )
            .arg(daemon_port())
            .arg(
                Arg::new("no-open")
                    .long("no-open")
                    .action(ArgAction::SetTrue)
                    .help("print the address, do not open a browser"),
            ),
        )
        .subcommand(
            common(Command::new("serve").about("headless daemon in the foreground"))
                .arg(daemon_port()),
        )
        .subcommand(
            common(Command::new("run").about("one-shot run of a step script, no window"))
                .arg(
                    Arg::new("steps")
                        .long("steps")
                        .required(true)
                        .help("e.g. \"tap-text 'Tap me'; wait 61s; shot\""),
                )
                .arg(
                    Arg::new("out")
                        .long("out")
                        .default_value(".emu/run")
                        .help("directory for shots and texts.json"),
                ),
        )
        .subcommand(Command::new("mcp").about("MCP server for AI agents on stdin/stdout"));
    for (verb, usage) in command::verbs() {
        cmd = cmd.subcommand(
            Command::new(verb)
                .about(format!("send to the running daemon: {usage}"))
                .allow_negative_numbers(true)
                .arg(Arg::new("words").num_args(0..).help("arguments, see usage"))
                .arg(
                    Arg::new("port")
                        .long("port")
                        .value_parser(clap::value_parser!(u16))
                        .help("daemon port (default: from daemon.json)"),
                ),
        );
    }
    cmd
}

pub fn main(args: Vec<OsString>) -> i32 {
    // not locked for the whole run: `inkemu mcp` writes stdout from tokio's blocking threads
    run_cli(
        args,
        &paths::state_root(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

pub fn run_cli(
    args: Vec<OsString>,
    state_root: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut argv = vec![OsString::from("inkemu")];
    argv.extend(args);
    let matches = match parser().try_get_matches_from(argv) {
        Ok(m) => m,
        Err(e) => {
            let code = if e.use_stderr() { 2 } else { 0 };
            let text = e.render().to_string();
            let _ = if code == 0 {
                write!(out, "{text}")
            } else {
                write!(err, "{text}")
            };
            return code;
        }
    };
    let Some((name, sub)) = matches.subcommand() else {
        return 2;
    };
    match name {
        "window" | "serve" | "run" => session_command(name, sub, state_root, out, err),
        "mcp" => crate::mcp::main(),
        verb => {
            let words = sub
                .get_many::<String>("words")
                .map(|w| w.cloned().collect())
                .unwrap_or_default();
            client(
                verb,
                words,
                sub.get_one::<u16>("port").copied(),
                state_root,
                out,
                err,
            )
        }
    }
}

fn fail(err: &mut dyn Write, msg: &str, code: i32) -> i32 {
    let _ = writeln!(err, "inkemu: {msg}");
    code
}

fn client(
    verb: &str,
    words: Vec<String>,
    port: Option<u16>,
    state_root: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut all = vec![verb.to_owned()];
    all.extend(words);
    let (cmd, mut args) = match command::parse_words(&all) {
        Ok(parsed) => parsed,
        Err(e) => return fail(err, &e, 2),
    };
    if cmd == "shot" {
        // the daemon has another working directory
        if let Some(p) = args.get("path").and_then(|v| v.as_str()) {
            let abs = paths::absolute(Path::new(p));
            args.insert("path".into(), abs.to_string_lossy().into());
        }
    }
    let port = match port {
        Some(p) => p,
        None => match daemon::read_info(state_root) {
            Some(info) => info.port,
            None => return fail(err, NO_DAEMON, 2),
        },
    };
    let value = match daemon::post_command(port, &cmd, &args) {
        Ok(v) => v,
        Err(e) => return fail(err, &e, 2),
    };
    let reply = Reply::from_value(value);
    let _ = writeln!(out, "{}", command::format_result(&cmd, &reply));
    if reply.ok != Some(true) {
        let text = match &reply.error {
            Some(Some(e)) => e.clone(),
            _ => "the daemon reported an error".to_owned(),
        };
        return fail(err, &text, 1);
    }
    0
}

fn opt(sub: &ArgMatches, name: &str) -> Option<String> {
    sub.get_one::<String>(name).cloned()
}

/// Starts the system opener without waiting for it; a failure is only reported.
fn open_browser(url: &str, err: &mut dyn Write) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut cmd = std::process::Command::new(opener);
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // a browser that xdg-open starts must not get the Ctrl+C meant for inkemu
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let spawned = cmd.spawn();
    match spawned {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => {
            let _ = writeln!(
                err,
                "inkemu: cannot open a browser ({e}); open the address yourself"
            );
        }
    }
}

fn session_command(
    name: &str,
    sub: &ArgMatches,
    state_root: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if name != "run" {
        if let Some(live) = daemon::read_info(state_root) {
            let app = opt(sub, "app").unwrap_or_default();
            if name == "window"
                && live.window
                && live.app == paths::app_id_of(Path::new(&app), None)
            {
                let url = format!("http://127.0.0.1:{}/", live.port);
                let _ = writeln!(
                    out,
                    "inkemu window: {url} (already running, pid {})",
                    live.pid
                );
                let _ = out.flush();
                let given = |n: &str| sub.value_source(n) == Some(ValueSource::CommandLine);
                let port_differs =
                    given("port") && sub.get_one::<u16>("port").copied() != Some(live.port);
                if port_differs
                    || ["net", "fresh", "time", "state", "fixtures"]
                        .into_iter()
                        .any(given)
                {
                    let _ = writeln!(
                        err,
                        "inkemu window: options ignored: the running daemon keeps its own; \
                         run inkemu stop first"
                    );
                }
                if !sub.get_flag("no-open") {
                    open_browser(&url, err);
                }
                return 0;
            }
            return fail(
                err,
                &format!(
                    "a daemon is already running (pid {}, port {}, app {})",
                    live.pid, live.port, live.app
                ),
                2,
            );
        }
    }
    let app = opt(sub, "app").unwrap_or_default();
    if !Path::new(&app).is_dir() {
        return fail(err, &format!("no such app directory: {app}"), 2);
    }
    let opts = SessionOptions {
        state_dir: opt(sub, "state").map(PathBuf::from),
        fixtures_dir: opt(sub, "fixtures").map(PathBuf::from),
        net: opt(sub, "net").unwrap_or_default(),
        fresh: sub.get_flag("fresh"),
        start_time: opt(sub, "time"),
        ..SessionOptions::default()
    };
    let mut s = match Session::open(Path::new(&app), opts) {
        Ok(s) => s,
        Err(e) => return fail(err, &e, 2),
    };
    if name == "serve" || name == "window" {
        let port = sub.get_one::<u16>("port").copied().unwrap_or(DEFAULT_PORT);
        let window = name == "window";
        let open = window && !sub.get_flag("no-open");
        let served = daemon::serve(&mut s, port, window, |port| {
            if !window {
                return;
            }
            let url = format!("http://127.0.0.1:{port}/");
            let _ = writeln!(
                out,
                "inkemu window: {url} (Ctrl+C or Stop on the page ends it)"
            );
            let _ = out.flush();
            if open {
                open_browser(&url, err);
            }
        });
        if let Err(e) = served {
            return fail(err, &e, 2);
        }
        return i32::from(!s.core().errors().is_empty());
    }
    let steps = opt(sub, "steps").unwrap_or_default();
    let out_dir = PathBuf::from(opt(sub, "out").unwrap_or_default());
    match command::run_steps(&mut s, &steps, &out_dir, out) {
        Ok(_) => {}
        Err(RunError::Usage(e)) => return fail(err, &e, 2),
        Err(RunError::Step(e)) => return fail(err, &format!("step failed: {e}"), 1),
    }
    for w in s.core().warnings().iter() {
        let _ = writeln!(err, "WARN: {w}");
    }
    let errors = s.core().errors();
    for e in errors.iter() {
        let _ = writeln!(err, "ERROR: {e}");
    }
    i32::from(!errors.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn cli(args: &[&str]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let root = tempfile::tempdir().unwrap();
        let code = run_cli(
            args.iter().map(OsString::from).collect(),
            root.path(),
            &mut out,
            &mut err,
        );
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    fn hello() -> String {
        format!("{}/../../examples/hello", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn help_exits_zero_on_stdout() {
        for args in [&["--help"][..], &["run", "-h"], &["tap", "--help"]] {
            let (code, out, err) = cli(args);
            assert_eq!(code, 0, "{args:?}");
            assert!(out.contains("inkemu") || out.contains("Usage"), "{out}");
            assert!(err.is_empty());
        }
        let (_, out, _) = cli(&["run", "--help"]);
        assert!(out.contains("directory for shots and texts.json"), "{out}");
    }

    #[test]
    fn parse_errors_exit_two() {
        for args in [
            &[][..],
            &["bogus"],
            &["run", &hello(), "--net", "weird", "--steps", "shot"],
            &["run", &hello()],
            &["serve", &hello(), "--port", "abc"],
            &["tap", "--port"],
        ] {
            let (code, out, err) = cli(args);
            assert_eq!(code, 2, "{args:?}");
            assert!(out.is_empty() && !err.is_empty());
        }
    }

    #[test]
    fn non_utf8_argument_is_a_usage_error() {
        use std::os::unix::ffi::OsStringExt;
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let bad = OsString::from_vec(vec![b'x', 0xff]);
        let root = tempfile::tempdir().unwrap();
        let code = run_cli(
            vec!["tap-text".into(), bad],
            root.path(),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 2);
    }

    #[test]
    fn negative_numbers_and_port_among_words() {
        let m = parser()
            .try_get_matches_from(["inkemu", "tap", "-5", "10", "--port", "7", "extra"])
            .unwrap();
        let (_, sub) = m.subcommand().unwrap();
        let words: Vec<_> = sub.get_many::<String>("words").unwrap().collect();
        assert_eq!(words, ["-5", "10", "extra"]);
        assert_eq!(sub.get_one::<u16>("port"), Some(&7));
        let m = parser()
            .try_get_matches_from(["inkemu", "tap", "--port=9", "1", "2"])
            .unwrap();
        assert_eq!(m.subcommand().unwrap().1.get_one::<u16>("port"), Some(&9));
    }

    #[test]
    fn long_options_take_equals_but_no_prefixes() {
        let m = parser()
            .try_get_matches_from([
                "inkemu",
                "serve",
                "app",
                "--fresh",
                "--net=live",
                "--port",
                "0",
            ])
            .unwrap();
        let (_, sub) = m.subcommand().unwrap();
        assert!(sub.get_flag("fresh"));
        assert_eq!(sub.get_one::<String>("net").unwrap(), "live");
        assert_eq!(sub.get_one::<u16>("port"), Some(&0));
        for args in [
            &["serve", "app", "--fre"][..],
            &["serve", "app", "--ne=live"],
            &["tap", "1", "2", "--por", "7"],
        ] {
            let (code, out, err) = cli(args);
            assert_eq!(code, 2, "{args:?}");
            assert!(
                out.is_empty() && err.contains("unexpected argument"),
                "{err}"
            );
        }
    }

    #[test]
    fn there_is_no_help_subcommand() {
        let (code, out, err) = cli(&["help"]);
        assert_eq!(code, 2);
        assert!(
            out.is_empty() && err.contains("unrecognized subcommand 'help'"),
            "{err}"
        );
    }

    #[test]
    fn a_missing_app_directory_is_a_usage_error() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("no-such-app");
        let file = tmp.path().join("file");
        fs::write(&file, b"").unwrap();
        for app in [&missing, &file] {
            let app = app.to_str().unwrap();
            for args in [
                vec!["run", app, "--steps", "shot", "--state", app],
                vec!["serve", app, "--port", "0", "--state", app],
            ] {
                let (code, out, err) = cli(&args);
                assert_eq!(code, 2, "{args:?}");
                assert!(out.is_empty());
                assert_eq!(err, format!("inkemu: no such app directory: {app}\n"));
            }
        }
        assert!(!missing.exists());
    }

    /// `window`/`serve` in-process with a temp state root (also `INKEMU_STATE_ROOT`, which `serve` reads).
    struct Daemon {
        root: PathBuf,
        tmp: tempfile::TempDir,
        handle: std::thread::JoinHandle<(i32, String, String)>,
        info: daemon::Info,
    }

    fn start(verb: &'static str) -> (Daemon, std::sync::MutexGuard<'static, ()>) {
        let guard = daemon::SERVE_LOOP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        std::env::set_var("INKEMU_STATE_ROOT", &root);
        let args = daemon_args(tmp.path(), verb, &hello());
        let r = root.clone();
        let handle = std::thread::spawn(move || {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = run_cli(
                args.iter().map(OsString::from).collect(),
                &r,
                &mut out,
                &mut err,
            );
            (
                code,
                String::from_utf8_lossy(&out).into_owned(),
                String::from_utf8_lossy(&err).into_owned(),
            )
        });
        let t0 = std::time::Instant::now();
        let info = loop {
            if let Some(i) = daemon::read_info(&root) {
                break i;
            }
            assert!(t0.elapsed().as_secs() < 20, "the daemon did not start");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        (
            Daemon {
                root,
                tmp,
                handle,
                info,
            },
            guard,
        )
    }

    fn daemon_args(tmp: &Path, verb: &str, app: &str) -> Vec<String> {
        let p = |n: &str| tmp.join(n).to_string_lossy().into_owned();
        let mut a: Vec<String> = [verb, app, "--port", "0", "--fresh", "--state"]
            .map(String::from)
            .into();
        a.extend([p("state"), "--fixtures".into(), p("fx")]);
        if verb == "window" {
            a.push("--no-open".into());
        }
        a
    }

    fn cli_in(root: &Path, args: &[String]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_cli(
            args.iter().map(OsString::from).collect(),
            root,
            &mut out,
            &mut err,
        );
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    fn stop(d: Daemon) -> (i32, String, String) {
        let (code, _, err) = cli_in(&d.root, &["stop".into()]);
        assert_eq!(code, 0, "{err}");
        let r = d.handle.join().unwrap();
        std::env::remove_var("INKEMU_STATE_ROOT");
        assert!(!d.root.join("daemon.json").exists());
        drop(d.tmp);
        r
    }

    #[test]
    fn window_serves_the_page_and_stops_on_remote_stop() {
        use std::io::Read;
        let (d, _guard) = start("window");
        assert!(d.info.window);
        let mut c = std::net::TcpStream::connect(("127.0.0.1", d.info.port)).unwrap();
        write!(
            c,
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            d.info.port
        )
        .unwrap();
        let mut page = String::new();
        c.read_to_string(&mut page).unwrap();
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains(r#"data-backend="daemon""#));
        let port = d.info.port;
        let (code, out, err) = stop(d);
        assert_eq!(code, 0, "{err}");
        assert_eq!(
            out,
            format!(
                "inkemu window: http://127.0.0.1:{port}/ (Ctrl+C or Stop on the page ends it)\n"
            )
        );
        assert!(err.is_empty(), "{err}");
    }

    #[test]
    fn a_second_window_for_the_same_app_reports_the_running_one() {
        let (d, _guard) = start("window");
        let again = format!(
            "inkemu window: http://127.0.0.1:{}/ (already running, pid {})\n",
            d.info.port, d.info.pid
        );
        let bare: Vec<String> = ["window", &hello(), "--no-open"].map(String::from).into();
        let port = d.info.port.to_string();
        let same_port: Vec<String> = [&bare[..], &["--port".into(), port]].concat();
        for args in [bare, same_port] {
            let (code, out, err) = cli_in(&d.root, &args);
            assert_eq!((code, out.as_str(), err.as_str()), (0, again.as_str(), ""));
        }
        let ignored =
            "inkemu window: options ignored: the running daemon keeps its own; run inkemu stop first\n";
        let args = daemon_args(d.tmp.path(), "window", &hello());
        let (code, out, err) = cli_in(&d.root, &args);
        assert_eq!(
            (code, out.as_str(), err.as_str()),
            (0, again.as_str(), ignored)
        );
        stop(d);
    }

    #[test]
    fn window_for_another_app_or_beside_serve_is_refused() {
        let (d, guard) = start("window");
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("manifest.json"), r#"{"app_id": "other"}"#).unwrap();
        let args = daemon_args(d.tmp.path(), "window", other.path().to_str().unwrap());
        let (code, out, err) = cli_in(&d.root, &args);
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(
            err.starts_with("inkemu: a daemon is already running (pid "),
            "{err}"
        );
        stop(d);
        drop(guard);

        let (d, _guard) = start("serve");
        let args = daemon_args(d.tmp.path(), "window", &hello());
        let (code, out, err) = cli_in(&d.root, &args);
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(
            err.starts_with("inkemu: a daemon is already running (pid "),
            "{err}"
        );
        let (code, out, _) = stop(d);
        assert_eq!(code, 0);
        assert!(out.is_empty());
    }

    fn run_args(tmp: &Path, steps: &str) -> Vec<String> {
        let p = |n: &str| tmp.join(n).to_string_lossy().into_owned();
        vec![
            "run".into(),
            hello(),
            "--fresh".into(),
            "--state".into(),
            p("state"),
            "--fixtures".into(),
            p("fx"),
            "--out".into(),
            p("out"),
            "--steps".into(),
            steps.into(),
        ]
    }

    fn run(tmp: &Path, steps: &str) -> (i32, String, String) {
        let args = run_args(tmp, steps);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        cli(&refs)
    }

    #[test]
    fn run_hello_writes_texts_and_shot() {
        let tmp = tempfile::tempdir().unwrap();
        let (code, out, err) = run(tmp.path(), "tap-text 'Tap me'; texts; shot");
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("Taps: 1"), "{out}");
        assert!(tmp.path().join("out/001.png").exists());
        let texts = fs::read_to_string(tmp.path().join("out/texts.json")).unwrap();
        assert!(texts.contains("Taps: 1"));
    }

    #[test]
    fn run_usage_and_step_failures() {
        let tmp = tempfile::tempdir().unwrap();
        let (code, _, err) = run(tmp.path(), "jump 1");
        assert_eq!(code, 2);
        assert!(err.starts_with("inkemu: "));
        assert!(!tmp.path().join("out/texts.json").exists());
        let (code, _, err) = run(tmp.path(), "tap-text Nope; shot");
        assert_eq!(code, 1);
        assert!(err.starts_with("inkemu: step failed: "), "{err}");
        assert!(tmp.path().join("out/texts.json").exists());
    }

    #[test]
    fn a_failure_without_an_error_text_says_so() {
        use std::io::Read;
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port().to_string();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf);
            let body = r#"{"ok": false}"#;
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = c.read(&mut buf);
        });
        let (code, _, err) = cli(&["state", "--port", &port]);
        h.join().unwrap();
        assert_eq!(code, 1);
        assert_eq!(err, "inkemu: the daemon reported an error\n");
    }

    #[test]
    fn unreachable_daemon_is_a_usage_error() {
        // 1 is never a daemon port, so the connection fails
        let (code, _, err) = cli(&["texts", "--port", "1"]);
        assert_eq!(code, 2, "{err}");
    }
}
