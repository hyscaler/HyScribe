// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use std::os::unix::fs::PermissionsExt;

/// Any unprivileged user id.
const USER: u32 = 1000;

pub(crate) struct Output {
    pub(crate) code: u8,
    pub(crate) out: String,
    pub(crate) err: String,
}

/// Every permission `found` asks for approved, as `hyscribe plugin grants
/// --approve-all` approves them.
pub(crate) fn approve_every(found: &hyscribe_ext::installed::Installed) {
    use hyscribe_ext::decisions;
    let every = hyscribe_ext::items::of(&found.manifest);
    let asked = decisions::Asked {
        approve: &every,
        refuse: &Default::default(),
        seen: None,
        user: 0,
        at: decisions::now(),
    };
    let plugins = found.folder.parent().unwrap();
    decisions::decide(plugins, &found.manifest.id, asked).unwrap();
}

pub(crate) fn run_with(args: &[&str], env: &[(&str, &str)], home: &std::path::Path) -> Output {
    let env = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    run_as(
        args,
        env,
        home,
        USER,
        (PathBuf::from("/bin/false"), Vec::new()),
    )
}

/// The object cache's settings and stamp file are process-wide
/// (`hyscribe_db::cache::configure`), so in-process commands that set them
/// take turns and clear the stamp file before the next runs.
static CACHE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Holds [`CACHE`] until dropped, when the process's object cache returns
/// to its environment defaults so no later commit writes into this test's
/// folder.
pub(crate) struct CacheGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for CacheGuard {
    fn drop(&mut self) {
        hyscribe_db::cache::configure(hyscribe_db::cache::Settings::environment());
    }
}

/// Takes [`CACHE`] until the guard is dropped.
pub(crate) fn lock_cache() -> CacheGuard {
    let _lock = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    CacheGuard { _lock }
}

pub(crate) fn run_as(
    args: &[&str],
    env: HashMap<String, String>,
    home: &std::path::Path,
    euid: u32,
    server: (PathBuf, Vec<OsString>),
) -> Output {
    let _cache = (args.first() != Some(&"service")).then(lock_cache);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(Context {
        args: std::iter::once("hyscribe")
            .chain(args.iter().copied())
            .map(OsString::from)
            .collect(),
        env,
        home: home.to_path_buf(),
        euid,
        server,
        input: &mut std::io::empty(),
        terminal: None,
        screen: false,
        out: &mut out,
        err: &mut err,
    });
    Output {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

/// A writer that always fails, like a closed terminal.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn version_names_license_and_source() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(&["version"], &[], home.path());
    assert_eq!(output.code, 0);
    assert_eq!(
        output.out,
        format!(
            "hyscribe {}\nLicense: AGPL-3.0-or-later\nSource: {SOURCE_URL}\n",
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn usage_errors_go_to_stderr_and_help_to_stdout() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(&["frobnicate"], &[], home.path());
    assert_eq!(output.code, 2);
    assert!(output.err.contains("unrecognized subcommand"));
    let output = run_with(&["--help"], &[], home.path());
    assert_eq!(output.code, 0);
    assert!(output.out.contains("Usage: hyscribe"));
}

#[test]
fn config_check_without_config_reports_setup_mode() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(&["config", "check"], &[], home.path());
    assert_eq!(output.code, 0);
    assert_eq!(
        output.out,
        format!(
            "No configuration in {}: HyScribe will start in setup mode.\n",
            home.path().display()
        )
    );
}

#[test]
fn config_check_describes_without_secrets() {
    let home = tempfile::tempdir().unwrap();
    let env = [
        ("DB_NAME", "wordpress"),
        ("DB_USER", "wp"),
        ("DB_PASSWORD", "hunter2"),
        ("AUTH_KEY", "k3y"),
    ];
    let output = run_with(&["config", "check"], &env, home.path());
    assert_eq!(output.code, 0);
    assert_eq!(
        output.out,
        "Configuration OK\n\
         Database: wp@localhost:3306/wordpress (password set, prefix wp_, charset utf8mb4)\n\
         Listen: 127.0.0.1:8080\n\
         Mode: shadow (read only)\n\
         Uploads: hyscribe/uploads\n\
         Keys and salts: 1 of 8 set\n"
    );
    assert!(!output.out.contains("hunter2") && !output.out.contains("k3y"));
    let private = [
        ("BEHIND_PROXY", "true"),
        ("TRUSTED_PROXIES", "private"),
        ("BIND_HOST", "0.0.0.0"),
    ];
    let env: Vec<_> = env.into_iter().chain(private).collect();
    let output = run_with(&["config", "check"], &env, home.path());
    assert_eq!(output.code, 0);
    assert!(output.out.contains("Listen: 0.0.0.0:8080 behind a proxy\n"));
    assert!(output.out.ends_with(
        "Keys and salts: 1 of 8 set\nwarning: TRUSTED_PROXIES=private believes \
         X-Forwarded-For from every loopback and private peer: the HTTP port must be \
         reachable only through the platform's proxy.\n"
    ));
}

#[test]
fn the_proxies_are_trusted_only_behind_a_proxy() {
    let values = |extra: &[(&str, &str)]| {
        let mut map: std::collections::HashMap<String, String> =
            [("DB_NAME", "b"), ("DB_USER", "w")]
                .into_iter()
                .chain(extra.iter().copied())
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
        map.entry("PORT".into()).or_insert("8080".into());
        hyscribe_config::from_map(&map).unwrap()
    };
    assert_eq!(super::trusted_proxies(&values(&[])), None);
    let behind = values(&[("BEHIND_PROXY", "true"), ("TRUSTED_PROXIES", "10.0.0.0/8")]);
    let list = super::trusted_proxies(&behind).unwrap();
    assert_eq!(list, behind.trusted_proxies);
    assert_eq!(list.len(), 1);
    assert_eq!(super::private_proxies_warning(&behind), None);
    let private = [("TRUSTED_PROXIES", "private")];
    assert_eq!(super::private_proxies_warning(&values(&private)), None);
    let warning = "warning: TRUSTED_PROXIES=private believes X-Forwarded-For from every \
                   loopback and private peer: the HTTP port must be reachable only through \
                   the platform's proxy.";
    for bind in [
        "127.0.0.1",
        "0.0.0.0",
        "::",
        "10.1.2.3",
        "fd00::1",
        "::ffff:192.168.0.1",
    ] {
        let config = values(&[
            ("BEHIND_PROXY", "true"),
            ("TRUSTED_PROXIES", "private"),
            ("BIND_HOST", bind),
        ]);
        let found = super::private_proxies_warning(&config);
        assert_eq!(found.as_deref(), Some(warning), "{bind}");
    }
    for bind in ["203.0.113.5", "2001:db8::5", "169.254.0.1"] {
        let config = values(&[
            ("BEHIND_PROXY", "true"),
            ("TRUSTED_PROXIES", "10.0.0.0/8,private"),
            ("BIND_HOST", bind),
        ]);
        let public = format!("{warning} BIND_HOST {bind} is not a loopback or private address.");
        let found = super::private_proxies_warning(&config);
        assert_eq!(found, Some(public), "{bind}");
    }
}

#[test]
fn config_check_reads_dir_option() {
    let home = tempfile::tempdir().unwrap();
    let site = tempfile::tempdir().unwrap();
    let path = site.path().join(".env");
    std::fs::write(
        &path,
        "DB_NAME=blog\nDB_USER=wp\nMODE=primary\nBEHIND_PROXY=true\nUPLOADS_DIR=/srv/uploads\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let dir = site.path().to_str().unwrap();
    let output = run_with(&["config", "check", "--dir", dir], &[], home.path());
    assert_eq!(output.code, 0, "{}", output.err);
    assert!(output.out.contains("password not set"));
    assert!(
        output
            .out
            .contains("Listen: 127.0.0.1:8080 behind a proxy\n")
    );
    assert!(output.out.contains("Mode: primary\n"));
    assert!(output.out.contains("Uploads: /srv/uploads\n"));
}

#[test]
fn config_check_says_where_a_bucket_keeps_the_uploads() {
    let home = tempfile::tempdir().unwrap();
    let site = tempfile::tempdir().unwrap();
    let path = site.path().join(".env");
    std::fs::write(
        &path,
        "DB_NAME=blog\nDB_USER=wp\nSTORAGE=s3\nSTORAGE_BUCKET=media-bucket\nSTORAGE_REGION=us-east-1\nSTORAGE_ACCESS_KEY_ID=id\nSTORAGE_SECRET_ACCESS_KEY=hush\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let dir = site.path().to_str().unwrap();
    let output = run_with(&["config", "check", "--dir", dir], &[], home.path());
    assert_eq!(output.code, 0, "{}", output.err);
    assert!(
        output
            .out
            .contains("Uploads: in s3 bucket media-bucket/uploads, proxy mode\n")
    );
    assert!(!output.out.contains("hush"));
}

/// `HYSCRIBE_HOME` moves the installation out of the binary's folder, as
/// the container image does; anything but an absolute folder is refused.
#[test]
fn hyscribe_home_names_the_installation() {
    let binary = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("file");
    std::fs::write(&file, "").unwrap();
    let check = |home: &str| {
        let env = [("HYSCRIBE_HOME", home)];
        run_with(&["config", "check"], &env, binary.path())
    };
    let setup = |dir: &std::path::Path| {
        format!(
            "No configuration in {}: HyScribe will start in setup mode.\n",
            dir.display()
        )
    };
    let output = check(data.path().to_str().unwrap());
    let data_dir = std::fs::canonicalize(data.path()).unwrap();
    assert_eq!((output.code, output.out), (0, setup(&data_dir)));
    let output = check("");
    assert_eq!(output.out, setup(binary.path()));
    for refused in [".", "/nonexistent-hyscribe-home", file.to_str().unwrap()] {
        let output = check(refused);
        assert_eq!(output.code, 1);
        let reason = "it must be the absolute path of an existing folder";
        assert_eq!(
            output.err,
            format!("error: HYSCRIBE_HOME is {refused}: {reason}\n")
        );
        assert_eq!(output.out, "");
    }
}

#[test]
fn config_check_reports_errors() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(&["config", "check"], &[("DB_NAME", "x")], home.path());
    assert_eq!(output.code, 1);
    assert_eq!(output.err, "error: DB_USER is not set\n");
}

#[test]
fn closed_stdout_is_an_error() {
    let home = tempfile::tempdir().unwrap();
    for args in [&["version"][..], &["config", "check"][..]] {
        let mut err = Vec::new();
        let code = run(Context {
            args: std::iter::once("hyscribe")
                .chain(args.iter().copied())
                .map(OsString::from)
                .collect(),
            env: HashMap::new(),
            home: home.path().to_path_buf(),
            euid: USER,
            server: (PathBuf::from("/bin/false"), Vec::new()),
            input: &mut std::io::empty(),
            terminal: None,
            screen: false,
            out: &mut Closed,
            err: &mut err,
        });
        assert_eq!(code, 1);
        assert_eq!(String::from_utf8(err).unwrap(), "error: closed\n");
    }
    let mut closed = Closed;
    assert!(closed.flush().is_ok());
}

const CHILD_HOME: &str = "HYSCRIBE_TEST_CHILD_HOME";

/// The words after `hyscribe` a child runs; `start` when not set.
const CHILD_COMMAND: &str = "HYSCRIBE_TEST_CHILD_COMMAND";

/// When started by [`child_server`] or [`child_run`], this test binary runs
/// `hyscribe start`, or the command given, in process. Run normally, it does
/// nothing.
#[test]
fn child_server_main() {
    let Ok(home) = std::env::var(CHILD_HOME) else {
        return;
    };
    let command = std::env::var(CHILD_COMMAND).unwrap_or_else(|_| "start".into());
    // Real standard output, which is the log, so lines appear while it runs.
    let code = run(Context {
        args: ["hyscribe"]
            .into_iter()
            .chain(command.split(' '))
            .map(OsString::from)
            .collect(),
        env: std::env::vars().collect(),
        home: PathBuf::from(home),
        euid: USER,
        server: (PathBuf::from("/bin/false"), Vec::new()),
        input: &mut std::io::empty(),
        terminal: None,
        screen: false,
        out: &mut std::io::stdout(),
        err: &mut std::io::stderr(),
    });
    assert_eq!(code, 0);
}

/// The server command `service start` runs in tests: this test binary.
fn child_server() -> (PathBuf, Vec<OsString>) {
    (
        std::env::current_exe().unwrap(),
        ["--exact", "tests::child_server_main", "--nocapture", "-q"]
            .map(OsString::from)
            .to_vec(),
    )
}

/// Runs `hyscribe` with `command` in a process of its own, as an operator
/// does: the object cache's settings, its stamp file's place among them,
/// are the process's, and a test running beside this one may set its own.
fn child_run(command: &str, env: &HashMap<String, String>, home: &std::path::Path) {
    let (program, args) = child_server();
    let ran = std::process::Command::new(program)
        .args(args)
        .envs(env)
        .env(CHILD_HOME, home)
        .env(CHILD_COMMAND, command)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{ran:?}");
}

/// The port the test site in `home` listens on: a free one, picked once.
fn site_port(home: &std::path::Path) -> u16 {
    let file = home.join("test-port");
    if let Ok(port) = std::fs::read_to_string(&file) {
        return port.parse().unwrap();
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    std::fs::write(&file, port.to_string()).unwrap();
    port
}

/// The default install fixture as environment variables.
fn fixture_db() -> Vec<(&'static str, String)> {
    let db = hyscribe_testkit::fixture_database();
    vec![
        ("DB_HOST", db.host),
        ("DB_PORT", db.port.to_string()),
        ("DB_NAME", db.name),
        ("DB_USER", db.user),
        ("DB_PASSWORD", db.password.expose().to_string()),
    ]
}

/// A site configured through the environment, for `home`.
fn site_env(home: &std::path::Path) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = fixture_db()
        .into_iter()
        .chain([
            ("PORT", site_port(home).to_string()),
            (CHILD_HOME, home.to_str().unwrap().to_string()),
        ])
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    if let Ok(profile) = std::env::var("LLVM_PROFILE_FILE") {
        env.insert("LLVM_PROFILE_FILE".to_string(), profile);
    }
    env
}

fn service(args: &[&str], home: &std::path::Path) -> Output {
    let args: Vec<&str> = std::iter::once("service")
        .chain(args.iter().copied())
        .collect();
    run_as(&args, site_env(home), home, USER, child_server())
}

fn pid_of(text: &str) -> u32 {
    let start = text.find("(pid ").unwrap() + 5;
    let rest = text.get(start..).unwrap();
    rest.get(..rest.find(')').unwrap())
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn service_lifecycle() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let log = home.join("logs/hyscribe.log");

    let started = service(&["start"], home);
    assert_eq!(started.code, 0, "{}", started.err);
    let pid = pid_of(&started.out);
    assert_eq!(
        started.out,
        format!("started (pid {pid})\nlogs: {}\n", log.display())
    );
    let again = service(&["start"], home);
    assert!(
        again
            .out
            .starts_with(&format!("already running (pid {pid})\n"))
    );

    // `service start` returns once the server listens, its lines logged.
    let running = format!(
        "hyscribe {} running (pid {pid}) in shadow (read only) mode, listening on http://127.0.0.1:{}",
        env!("CARGO_PKG_VERSION"),
        site_port(home)
    );
    let lines = std::fs::read_to_string(&log).unwrap();
    assert!(lines.contains(&running), "{lines}");
    // Shadow mode logs nobody in, with or without keys.
    assert!(!lines.contains("Nobody can log in"), "{lines}");
    // The default install is served from the fixture database.
    let page = http_get(site_port(home), "/?p=1");
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(page.contains("Hello world!"), "{page}");
    // Its theme is built in, so the log says nothing of it.
    let lines = std::fs::read_to_string(&log).unwrap();
    assert!(!lines.contains("not installed"), "{lines}");
    let status = service(&["status"], home);
    assert_eq!(status.code, 0);
    assert!(
        status
            .out
            .starts_with(&format!("running (pid {pid})\nlast log line: "))
    );
    let logged = service(&["log", "-n", "50"], home);
    assert!(logged.out.contains(&running), "{}", logged.out);

    let follower = {
        let home = home.to_path_buf();
        std::thread::spawn(move || service(&["log", "--follow"], &home))
    };
    let stopped = service(&["stop"], home);
    assert_eq!(stopped.out, format!("stopped (pid {pid})\n"));
    let followed = follower.join().unwrap();
    assert_eq!(followed.code, 0, "{}", followed.err);
    assert!(
        followed.out.contains("stopped on signal 15"),
        "{}",
        followed.out
    );

    let restarted = service(&["restart"], home);
    assert_eq!(restarted.code, 0, "{}", restarted.err);
    assert!(restarted.out.starts_with("not running\nstarted (pid "));
    let new_pid = pid_of(restarted.out.strip_prefix("not running\n").unwrap());
    let stopped = service(&["stop"], home);
    assert_eq!(stopped.out, format!("stopped (pid {new_pid})\n"));

    let status = service(&["status"], home);
    assert_eq!(status.code, EXIT_NOT_RUNNING);
    // The last line is the test harness's summary; the real binary's is
    // "stopped on signal 15", checked in tests/binary.rs.
    assert!(status.out.starts_with("not running\nlast log line: "));
}

#[test]
fn servers_refuse_root() {
    let home = tempfile::tempdir().unwrap();
    // No configuration: if the root check were missing, these would fail
    // fast on that instead of starting a server.
    for args in [
        &["start"][..],
        &["service", "start"],
        &["service", "restart"],
        &["setup"],
    ] {
        let output = run_as(args, HashMap::new(), home.path(), 0, child_server());
        assert_eq!(output.code, 1);
        assert_eq!(
            output.err,
            "error: refusing to run as root; run HyScribe as an unprivileged user\n"
        );
    }
}

/// With no configuration the server starts in setup mode, on the address
/// the environment gives (the wizard itself is tested in `setup::web`).
#[test]
fn servers_without_a_configuration_start_in_setup_mode() {
    let home = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    for args in [&["start"][..], &[]] {
        let output = run_with(args, &[("PORT", &port)], home.path());
        assert_eq!(output.code, 1);
        assert!(
            output
                .err
                .starts_with(&format!("error: cannot listen on 127.0.0.1:{port}: ")),
            "{}",
            output.err
        );
    }
    // Configuration errors are reported before anything starts.
    let output = run_with(&["start"], &[("DB_NAME", "x")], home.path());
    assert_eq!(output.err, "error: DB_USER is not set\n");
    let output = run_with(&["service", "restart"], &[("DB_NAME", "x")], home.path());
    assert_eq!(output.err, "error: DB_USER is not set\n");
}

/// An open pseudo terminal's answering end.
fn pty() -> std::fs::File {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let name = ptsname(&master, Vec::new()).unwrap();
    // The master stays open as long as the test runs.
    std::mem::forget(master);
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_str().unwrap())
        .unwrap()
}

/// At a terminal, a server without a configuration asks where to set up.
#[test]
fn a_terminal_is_asked_where_to_set_up() {
    use std::os::fd::AsFd;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("hyscribe");
    let wordpress = dir.path().join("site");
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir_all(wordpress.join("wp-content/uploads")).unwrap();
    std::fs::write(wordpress.join("wp-config.php"), setup::tests::wp_config("")).unwrap();
    let env = HashMap::new();
    let server = child_server();
    let site = Site {
        paths: Paths::new(&home),
        env: &env,
        euid: USER,
        server: &server,
        screen: false,
    };
    let tty = pty();
    let ask = |answers: &str, tty: Option<std::os::fd::BorrowedFd<'_>>| {
        let mut out = Vec::new();
        let mut term = setup::Terminal {
            input: &mut std::io::Cursor::new(answers.as_bytes().to_vec()),
            out: &mut out,
            tty,
        };
        let config = server_config(&site, &mut term).map(|config| config.is_some());
        (config, String::from_utf8(out).unwrap())
    };
    let question =
        "? No .env found. Set up in the browser or in the terminal? [browser/terminal]: ";
    let (config, out) = ask("maybe\nbrowser\n", Some(tty.as_fd()));
    assert_eq!(config, Ok(false));
    assert_eq!(
        out,
        format!("{question}  Answer browser or terminal.\n{question}")
    );
    let (config, _) = ask("\n", Some(tty.as_fd()));
    assert_eq!(config, Ok(false));
    let (config, _) = ask("x\ny\nz\nterminal\n", Some(tty.as_fd()));
    assert_eq!(
        config,
        Err("setup stopped: neither browser nor terminal was chosen".into())
    );
    // Not a terminal: setup mode, without a question.
    let null = std::fs::File::open("/dev/null").unwrap();
    assert_eq!(
        ask("terminal\n", Some(null.as_fd())),
        (Ok(false), String::new())
    );
    assert_eq!(ask("terminal\n", None), (Ok(false), String::new()));
    // The answers can end, or the terminal close, on the way.
    let ended = Err("setup stopped: the input ended before every question was answered".into());
    assert_eq!(ask("", Some(tty.as_fd())).0, ended);
    assert_eq!(ask("terminal\n", Some(tty.as_fd())).0, ended);
    let mut term = setup::Terminal {
        input: &mut std::io::Cursor::new(b"maybe\n".to_vec()),
        out: &mut setup::tests::FailAfter(1),
        tty: Some(tty.as_fd()),
    };
    assert_eq!(server_config(&site, &mut term), Err("closed".into()));
    // An environment the wizard's .env does not override still counts.
    let bogus = HashMap::from([("MODE".to_string(), "bogus".to_string())]);
    let mut out = Vec::new();
    let answers = format!("terminal\n{}", setup::tests::DEFAULTS);
    let mut term = setup::Terminal {
        input: &mut std::io::Cursor::new(answers.into_bytes()),
        out: &mut out,
        tty: Some(tty.as_fd()),
    };
    let overridden = Site {
        paths: Paths::new(&home),
        env: &bogus,
        euid: USER,
        server: &server,
        screen: false,
    };
    assert_eq!(
        server_config(&overridden, &mut term),
        Err("MODE is invalid: must be shadow or primary".into())
    );
    std::fs::remove_file(home.join(".env")).unwrap();
    let answers = format!("Terminal\n{}", setup::tests::DEFAULTS);
    let (config, out) = ask(&answers, Some(tty.as_fd()));
    assert_eq!(config, Ok(true), "{out}");
    let wrote = format!("Wrote {} (mode 600)\n", home.join(".env").display());
    assert!(out.ends_with(&wrote), "{out}");
    // With .env, nothing is asked.
    assert_eq!(ask("", Some(tty.as_fd())), (Ok(true), String::new()));
}

/// The wizard reads standard input (its answers are tested in
/// `setup::tests`).
#[test]
fn setup_reads_standard_input() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(&["setup"], &[], home.path());
    assert_eq!(output.code, 1);
    assert!(output.out.starts_with("? Path to the WordPress folder"));
    assert_eq!(
        output.err,
        "error: setup stopped: the input ended before every question was answered\n"
    );
}

#[test]
fn start_refuses_a_second_server() {
    let home = tempfile::tempdir().unwrap();
    let _lock = hyscribe_service::hold(&Paths::new(home.path())).unwrap();
    let output = run_as(
        &["start"],
        site_env(home.path()),
        home.path(),
        USER,
        child_server(),
    );
    assert_eq!(
        output.err,
        format!("error: already running (pid {})\n", std::process::id())
    );
}

#[test]
fn service_start_reports_a_failing_server() {
    let home = tempfile::tempdir().unwrap();
    let output = run_with(
        &["service", "start"],
        &[("DB_NAME", "x"), ("DB_USER", "y")],
        home.path(),
    );
    assert_eq!(output.code, 1);
    assert_eq!(
        output.err,
        "error: the server exited with code 1 while starting\n"
    );
    // The real server's reason, from the log.
    let mut env = site_env(home.path());
    env.insert("DB_PORT".into(), "1".into());
    let output = run_as(
        &["service", "start"],
        env,
        home.path(),
        USER,
        child_server(),
    );
    assert_eq!(output.code, 1);
    assert!(
        output
            .err
            .starts_with("error: the server exited with code ")
            && output
                .err
                .contains("\n  error: cannot connect to the database: "),
        "{}",
        output.err
    );
}

#[test]
fn service_commands_report_unreadable_files() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path());
    std::fs::create_dir_all(paths.logs_dir()).unwrap();
    std::fs::write(paths.log_file(), "").unwrap();
    std::fs::set_permissions(paths.log_file(), std::fs::Permissions::from_mode(0o000)).unwrap();
    for args in [&["status"][..], &["log"]] {
        let output = service(args, home.path());
        assert!(
            output.err.starts_with("error: cannot read "),
            "{}",
            output.err
        );
    }

    std::fs::create_dir_all(paths.run_dir()).unwrap();
    std::fs::write(paths.pid_file(), "").unwrap();
    std::fs::set_permissions(paths.pid_file(), std::fs::Permissions::from_mode(0o000)).unwrap();
    for args in [&["status"][..], &["stop"], &["restart"]] {
        let output = service(args, home.path());
        assert!(
            output.err.starts_with("error: cannot open "),
            "{}",
            output.err
        );
    }
}

#[test]
fn log_follow_reports_problems() {
    let home = tempfile::tempdir().unwrap();
    let output = service(&["log", "-f"], home.path());
    assert!(
        output.err.starts_with("error: cannot open "),
        "{}",
        output.err
    );

    let paths = Paths::new(home.path());
    std::fs::create_dir_all(paths.logs_dir()).unwrap();
    std::fs::write(paths.log_file(), "a line\n").unwrap();
    let mut err = Vec::new();
    let code = run(Context {
        args: ["hyscribe", "service", "log", "-f"]
            .map(OsString::from)
            .to_vec(),
        env: HashMap::new(),
        home: home.path().to_path_buf(),
        euid: USER,
        server: child_server(),
        input: &mut std::io::empty(),
        terminal: None,
        screen: false,
        out: &mut Closed,
        err: &mut err,
    });
    assert_eq!(code, 1);
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "error: cannot write the log: closed\n"
    );
}

/// A plain HTTP/1.1 GET to the local server, returning the raw response.
fn http_get(port: u16, path: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn start_reports_what_stops_it_serving() {
    let start = |extra: &[(&str, &str)], home: &std::path::Path| {
        let mut env = site_env(home);
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&["start"], env, home, USER, child_server())
    };
    let home = tempfile::tempdir().unwrap();
    let output = start(&[("DB_PORT", "1")], home.path());
    // A key to install from the browser with is read before the database.
    let keys = [
        ("EXTENSION_BROWSER_INSTALL", "on"),
        ("EXTENSION_TRUSTED_KEYS", "RWQx"),
        ("DB_PORT", "1"),
    ];
    let refused = start(&keys, home.path()).err;
    let unread = "error: EXTENSION_TRUSTED_KEYS: RWQx is not a minisign public key";
    assert!(refused.starts_with(unread), "{refused}");
    assert!(
        output
            .err
            .starts_with("error: cannot connect to the database: "),
        "{}",
        output.err
    );
    // Reads as the read only user, writes as a main user it cannot be.
    let read_user = [
        ("MODE", "primary"),
        ("DB_READ_USER", "wordpress_read"),
        ("DB_READ_PASSWORD", "reference-only"),
        ("DB_PASSWORD", "wrong"),
    ];
    let output = start(&read_user, home.path());
    assert!(
        output.err.starts_with("error: cannot open the writer: "),
        "{}",
        output.err
    );
    let refused = [("MODE", "primary"), ("DB_EXTENSION_USERS", "on")];
    let output = start(&refused, home.path());
    assert!(
        output
            .err
            .starts_with("error: DB_EXTENSION_USERS is on, but wordpress may not"),
        "{}",
        output.err
    );
    let output = start(&[("DB_PREFIX", "missing_")], home.path());
    assert!(
        output
            .err
            .starts_with("error: cannot read the site options: "),
        "{}",
        output.err
    );
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let output = start(&[("PORT", &port)], home.path());
    assert!(
        output
            .err
            .starts_with(&format!("error: cannot listen on 127.0.0.1:{port}: ")),
        "{}",
        output.err
    );
}

/// Stops the service in its folder when dropped, so a failing test leaves
/// no server writing to the scratch database.
struct Stopping<'a>(&'a std::path::Path);

impl Drop for Stopping<'_> {
    fn drop(&mut self) {
        service(&["stop"], self.0);
    }
}

/// In primary mode the login screen lets people log in: it has no read
/// only notice. The cron task runs the default install's due events.
#[test]
fn primary_mode_serves_a_login_screen() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    saves_with(&[]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut env = site_env(home);
    env.insert("MODE".into(), "primary".into());
    env.insert("DB_NAME".into(), "wordpress_saves".into());
    let run = |command: &str| {
        run_as(
            &["service", command],
            env.clone(),
            home,
            USER,
            child_server(),
        )
    };
    let started = run("start");
    let _stop = Stopping(home);
    assert_eq!(started.code, 0, "{}", started.err);
    let log = home.join("logs/hyscribe.log");
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !std::fs::read_to_string(&log)
        .unwrap_or_default()
        .contains("cron: wp_privacy_personal_data_cleanup_requests ran")
    {
        assert!(std::time::Instant::now() < deadline, "server never logged");
        std::thread::sleep(hyscribe_service::POLL);
    }
    let page = http_get(site_port(home), "/hs-login");
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(!page.contains("read only"), "{page}");
    // Its configuration has no keys and salts, which the log says.
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains("AUTH_KEY, SECURE_AUTH_KEY"), "{log}");
    assert!(log.contains("Nobody can log in"), "{log}");
    assert_eq!(run("stop").code, 0);
}

/// Primary mode opens the writer and logs what it refuses; shadow mode
/// opens none.
#[test]
fn the_writer_s_refusals_are_logged() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let database = hyscribe_testkit::fixture_database();
    let mut out = Vec::new();
    runtime.block_on(async {
        let shadow = open_writer(&database, Mode::Shadow, &mut out).await;
        assert!(shadow.unwrap().is_none());
        let primary = open_writer(&database, Mode::Primary, &mut out).await;
        assert!(primary.unwrap().is_some());
        assert!(out.is_empty());
        let missing = hyscribe_config::Database {
            prefix: hyscribe_config::Prefix::new("missing_").unwrap(),
            ..database.clone()
        };
        assert!(open_writer(&missing, Mode::Primary, &mut out).await.is_ok());
        let unreachable = hyscribe_config::Database {
            port: 1,
            ..database.clone()
        };
        let err = open_writer(&unreachable, Mode::Primary, &mut out).await;
        assert!(err.err().unwrap().starts_with("cannot open the writer: "));
    });
    let out = String::from_utf8(out).unwrap();
    assert!(out.starts_with("writes refused: "), "{out}");
    assert!(out.contains("missing_options"), "{out}");
    assert_eq!(out.lines().count(), 1, "{out}");
}

/// `wordpress_saves`, the scratch database, is changed one test at a time.
pub(crate) static SAVES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Loads the default install into `wordpress_saves` and runs `statements`.
pub(crate) fn saves_with(statements: &[String]) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        use sqlx::Connection as _;
        let db = hyscribe_config::Database {
            name: "wordpress_saves".into(),
            ..hyscribe_testkit::fixture_database()
        };
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        let options = sqlx::mysql::MySqlConnectOptions::new()
            .host(&db.host)
            .port(db.port)
            .database(&db.name)
            .username(&db.user)
            .password(db.password.expose());
        let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
        for statement in statements {
            sqlx::raw_sql(sqlx::AssertSqlSafe(statement.clone()))
                .execute(&mut conn)
                .await
                .unwrap();
        }
    });
}

/// `hyscribe cron run` runs the due events once in primary mode, with the
/// configuration's checks.
#[test]
fn cron_run_runs_the_due_events_once() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    saves_with(&[]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let cron = |extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&["cron", "run"], env, home, USER, child_server())
    };
    let shadow = cron(&[]);
    assert_eq!(
        shadow.err,
        "error: cron: off in shadow mode, which writes nothing\n"
    );
    assert_eq!(shadow.code, 1);
    let primary = [
        ("MODE", "primary"),
        ("DISABLE_WP_CRON", "true"),
        ("ALTERNATE_WP_CRON", "1"),
    ];
    let ran = cron(&primary);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(
        ran.out,
        "cron: ALTERNATE_WP_CRON is ignored; HyScribe makes no loopback request\n\
         cron: wp_privacy_delete_old_export_files ran\n\
         cron: wp_privacy_personal_data_cleanup_requests ran\ncron: wp_site_health_scheduled_check ran\n"
    );
    assert_eq!(cron(&primary[..1]).out, "");
    let unreachable = cron(&[("MODE", "primary"), ("DB_PORT", "1")]);
    assert!(
        unreachable
            .err
            .starts_with("error: cannot open the writer: "),
        "{}",
        unreachable.err
    );
    let root = run_as(&["cron", "run"], site_env(home), home, 0, child_server());
    assert!(
        root.err.starts_with("error: refusing to run as root"),
        "{}",
        root.err
    );
    let site = tempfile::tempdir().unwrap();
    std::fs::write(site.path().join("object-cache.php"), "<?php").unwrap();
    let uploads = site.path().join("uploads");
    let cached = cron(&[
        ("MODE", "primary"),
        ("UPLOADS_DIR", uploads.to_str().unwrap()),
    ]);
    assert!(
        cached.err.starts_with("error: cron: off, since "),
        "{}",
        cached.err
    );
    let stamp = home.join("cache").join("object-cache.stamp");
    // A command running beside this one may reset the process's object
    // cache before the commit, which then stamps its home: run again.
    let stamped = (0..5).any(|_| {
        saves_with(&[]);
        assert_eq!(cron(&primary).code, 0);
        stamp.exists()
    });
    assert!(stamped, "a primary run's commit tells the service");
    let none = run_with(&["cron", "run"], &[], home);
    assert_eq!(none.err, "error: no configuration: run ./hyscribe setup\n");
    let invalid = run_with(&["cron", "run"], &[("DB_NAME", "x")], home);
    assert_eq!(invalid.err, "error: DB_USER is not set\n");
}

/// `hyscribe cron run` from a scheduler, beside a service or another run
/// holding the `doing_cron` lock, waits for it: it runs nothing, leaves the
/// lock and exits 0; a lock its holder left over a minute ago is taken.
#[test]
fn cron_run_waits_for_a_held_lock() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let lock = |age: u32| {
        format!(
            "UPDATE wp_options SET option_value = CONCAT(UNIX_TIMESTAMP() - {age}, \
             '.0000000000000000000000') WHERE option_name = '_transient_doing_cron'"
        )
    };
    let cron = || {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.insert("MODE".into(), "primary".into());
        run_as(&["cron", "run"], env, home, USER, child_server())
    };
    saves_with(&[lock(0)]);
    let held = cron();
    assert_eq!(held.code, 0, "{}", held.err);
    assert_eq!(held.out, "cron: another process holds the lock; waiting\n");
    saves_with(&[lock(61)]);
    let taken = cron();
    assert_eq!(taken.code, 0, "{}", taken.err);
    assert_eq!(
        taken.out,
        "cron: wp_privacy_delete_old_export_files ran\n\
         cron: wp_privacy_personal_data_cleanup_requests ran\ncron: wp_site_health_scheduled_check ran\n"
    );
}

/// `hyscribe cache flush` replaces the stamp file the service checks.
#[test]
fn cache_flush_tells_the_service() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let flushed = run_as(
        &["cache", "flush"],
        site_env(home),
        home,
        USER,
        child_server(),
    );
    assert_eq!(flushed.code, 0, "{}", flushed.err);
    assert_eq!(
        flushed.out,
        "The service's object cache is emptied on its next read.\n"
    );
    assert!(home.join("cache").join("object-cache.stamp").exists());
    let root = run_as(&["cache", "flush"], site_env(home), home, 0, child_server());
    assert!(root.err.starts_with("error: refusing to run as root"));
}

/// `hyscribe storage check` reads the configuration, refuses root, and for
/// a local site has nothing to try.
#[test]
fn storage_check_reads_the_configuration() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let none = run_with(&["storage", "check"], &[], home);
    assert_eq!(none.err, "error: no configuration: run ./hyscribe setup\n");
    let local = run_as(
        &["storage", "check"],
        site_env(home),
        home,
        USER,
        child_server(),
    );
    assert_eq!(local.code, 0, "{}", local.err);
    assert!(local.out.starts_with("STORAGE is local"));
    let root = run_as(
        &["storage", "check"],
        site_env(home),
        home,
        0,
        child_server(),
    );
    assert!(root.err.starts_with("error: refusing to run as root"));
    let mut broken = site_env(home);
    broken.insert("STORAGE".into(), "s3".into());
    let refused = run_as(&["storage", "check"], broken, home, USER, child_server());
    assert_eq!(refused.err, "error: STORAGE_BUCKET is not set\n");
}

#[test]
fn the_start_log_says_whether_fetches_are_on() {
    assert_eq!(outbound_line(None), "outbound fetches off");
    assert_eq!(outbound_line(Some(&outbound())), "outbound fetches on");
    let net = std::sync::Arc::new(hyscribe_fetch::System);
    let bare = hyscribe_fetch::Client::new(
        hyscribe_fetch::RootCertStore::empty(),
        net,
        std::sync::Arc::new(()),
    );
    assert!(outbound_line(Some(&bare)).ends_with("no certificate store was found"));
}

/// The tasks' shared log passes every call through to the one log.
#[test]
fn the_shared_log_writes_through() {
    /// A log that says when it was flushed.
    struct Log(Vec<u8>);
    impl Write for Log {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.extend_from_slice(b"|");
            Ok(())
        }
    }
    let mut out = Log(Vec::new());
    let log = std::sync::Mutex::new(&mut out as &mut dyn Write);
    let mut shared = Shared(&log);
    assert_eq!(shared.write(b"a").unwrap(), 1);
    writeln!(shared, "b").unwrap();
    shared.flush().unwrap();
    assert_eq!(out.0, b"ab\n|");
}

/// A raw HTTP/1.1 request to the local server, returning the raw response.
fn http(port: u16, request: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

/// `method` of `path` with `cookie` and a form body.
fn http_form(port: u16, method: &str, path: &str, cookie: &str, form: &str) -> String {
    http(
        port,
        &format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
             Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n\
             Content-Length: {}\r\n\r\n{form}",
            form.len()
        ),
    )
}

/// The text after the last `start` in `text`, up to `end`.
fn between<'a>(text: &'a str, start: &str, end: char) -> &'a str {
    let at = text.rfind(start).unwrap() + start.len();
    let rest = text.get(at..).unwrap();
    rest.get(..rest.find(end).unwrap()).unwrap()
}

/// Waits until the log in `home` holds `text`, and returns the log.
fn logged(home: &std::path::Path, text: &str) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let log = std::fs::read_to_string(home.join("logs/hyscribe.log")).unwrap_or_default();
        if log.contains(text) {
            return log;
        }
        assert!(std::time::Instant::now() < deadline, "never logged {text}");
        std::thread::sleep(hyscribe_service::POLL);
    }
}

/// `service start` without `.env` serves the browser wizard, which writes
/// it; the same process then serves the site.
#[test]
fn setup_mode_hands_over_to_the_site() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("hyscribe");
    let wordpress = dir.path().join("site");
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir_all(wordpress.join("wp-content/uploads")).unwrap();
    let wp_config = setup::tests::wp_config("");
    std::fs::write(wordpress.join("wp-config.php"), wp_config).unwrap();
    let port = site_port(&home);
    let env: HashMap<String, String> = site_env(&home)
        .into_iter()
        .filter(|(key, _)| !key.starts_with("DB_"))
        .collect();
    let service = |command: &str, env: &HashMap<String, String>| {
        let args = ["service", command];
        run_as(&args, env.clone(), &home, USER, child_server())
    };
    let secret_file = home.join("logs/setup-secret");
    let setup = format!(
        "Setup mode: the address to open and the one-time setup secret are in {} until setup \
         mode ends\n",
        secret_file.display()
    );
    let setup = setup.as_str();
    let fresh = || std::fs::remove_file(home.join("logs/hyscribe.log")).unwrap();
    // Written, `.env` still loses to an environment it does not override.
    let mut bogus = env.clone();
    bogus.insert("MODE".into(), "bogus".into());
    let started = service("start", &bogus);
    assert!(started.out.ends_with(setup), "{}", started.err);
    through_the_wizard(&home, port, &wordpress);
    logged(&home, "error: MODE is invalid: must be shadow or primary");
    std::fs::remove_file(home.join(".env")).unwrap();
    fresh();
    assert!(!secret_file.exists());
    // Stopped in setup mode, as any server is. A terminal is shown the
    // secret, which is in the file until the stop and never in the log. A
    // file a killed server left does not stop it.
    std::fs::write(&secret_file, "stale\n").unwrap();
    let mut out = Vec::new();
    let code = run(Context {
        args: ["hyscribe", "service", "start"]
            .map(OsString::from)
            .to_vec(),
        env: env.clone(),
        home: home.clone(),
        euid: USER,
        server: child_server(),
        input: &mut std::io::empty(),
        terminal: None,
        screen: true,
        out: &mut out,
        err: &mut std::io::sink(),
    });
    assert_eq!(code, 0);
    let out = String::from_utf8(out).unwrap();
    let open = std::fs::read_to_string(&secret_file).unwrap();
    assert!(out.ends_with(&format!("Setup mode: {open}")), "{out}");
    let secret = between(&open, "setup secret ", '\n');
    assert_eq!(service("stop", &env).code, 0);
    let log = logged(&home, "stopped on signal 15");
    assert!(log.contains("setup secret in "), "{log}");
    assert!(!log.contains(secret), "{log}");
    assert!(!secret_file.exists());
    fresh();

    let started = service("start", &env);
    assert!(started.out.ends_with(setup), "{}", started.err);
    through_the_wizard(&home, port, &wordpress);
    logged(
        &home,
        &format!("in shadow (read only) mode, listening on http://127.0.0.1:{port}"),
    );
    assert!(!secret_file.exists());
    let page = http_get(port, "/?p=1");
    assert!(page.contains("Hello world!"), "{page}");
    assert_eq!(service("stop", &env).code, 0);
}

/// The wizard in `home` on `port` answered through step 2 for the site in
/// `wordpress`: the session and its form token, ready for the last answer.
fn to_the_last_step(
    home: &std::path::Path,
    port: u16,
    wordpress: &std::path::Path,
) -> (String, String) {
    let (session, csrf) = wizard_session(home, port);
    let sent = format!("_csrf={csrf}&path={}", wordpress.display());
    let page = http_form(port, "POST", "/installation/step-2", &session, &sent);
    assert!(page.contains("location: /installation/step-3"), "{page}");
    (session, csrf)
}

/// A site folder with the fixture's `wp-config.php`, as setup mode's step 2
/// is asked to read.
fn fixture_site(dir: &std::path::Path) -> std::path::PathBuf {
    let wordpress = dir.join("site");
    std::fs::create_dir_all(wordpress.join("wp-content/uploads")).unwrap();
    let wp_config = setup::tests::wp_config("");
    std::fs::write(wordpress.join("wp-config.php"), wp_config).unwrap();
    wordpress
}

/// The listener setup mode had is handed to the site, so the port never
/// closes: a client that connects again and again from before the wizard's
/// last answer until the site answers has no connection refused or reset,
/// and every one of them gets an HTTP answer.
#[test]
fn the_hand_over_refuses_no_connection() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("hyscribe");
    std::fs::create_dir(&home).unwrap();
    let wordpress = fixture_site(dir.path());
    let port = site_port(&home);
    let env: HashMap<String, String> = site_env(&home)
        .into_iter()
        .filter(|(key, _)| !key.starts_with("DB_"))
        .collect();
    let service = |command: &str| {
        run_as(
            &["service", command],
            env.clone(),
            &home,
            USER,
            child_server(),
        )
    };
    assert_eq!(service("start").code, 0);
    let (session, csrf) = to_the_last_step(&home, port, &wordpress);
    // One client, from just before the last answer to the first page the
    // site serves: what any of its connections meets goes into `met`.
    let met = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let trying = {
        let met = met.clone();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let mut served = false;
            let mut answers = 0;
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while !served && std::time::Instant::now() < deadline {
                let attempt =
                    std::net::TcpStream::connect(("127.0.0.1", port)).and_then(|mut stream| {
                        stream.write_all(
                            b"GET /?p=1 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                        )?;
                        let mut response = String::new();
                        stream.read_to_string(&mut response).map(|_| response)
                    });
                match attempt {
                    Ok(response) => {
                        answers += 1;
                        if !response.starts_with("HTTP/1.1 ") {
                            met.lock()
                                .unwrap()
                                .push(format!("not an HTTP answer: {response}"));
                        }
                        served = response.contains("Hello world!");
                    }
                    Err(err) => met.lock().unwrap().push(format!("connection: {err}")),
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            (answers, served)
        })
    };
    let sent = format!("_csrf={csrf}&MODE=shadow&PORT={port}");
    let page = http_form(port, "POST", "/installation/step-3", &session, &sent);
    assert!(page.contains("<h1>HyScribe is set up</h1>"), "{page}");
    let (answers, served) = trying.join().unwrap();
    let met = met.lock().unwrap();
    assert!(met.is_empty(), "the hand over met: {met:?}");
    assert!(served, "the site never answered, in {answers} answers");
    assert!(answers >= 2, "one answer only cannot show a hand over");
    assert_eq!(service("stop").code, 0);
}

/// Signs in to setup mode's pages in `home`, listening on `port`, with the
/// secret it gave: the session cookie and the token of the forms after it.
fn wizard_session(home: &std::path::Path, port: u16) -> (String, String) {
    let open = std::fs::read_to_string(home.join("logs/setup-secret")).unwrap();
    let secret = open
        .strip_prefix(&format!(
            "Open http://127.0.0.1:{port}/installation/step-1 and enter the one-time setup secret "
        ))
        .unwrap()
        .trim_end();
    let page = http_get(port, "/installation/step-1");
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    let token = between(&page, "name=\"_csrf\" value=\"", '"');
    let form = format!("hyscribe_setup_form={token}");
    let sent = format!("_csrf={token}&secret={secret}");
    let page = http_form(port, "POST", "/installation/step-1", &form, &sent);
    assert!(page.starts_with("HTTP/1.1 303 See Other"), "{page}");
    let session = format!("hyscribe_setup={}", between(&page, "hyscribe_setup=", ';'));
    let page = http_form(port, "GET", "/installation/step-2", &session, "");
    let csrf = between(&page, "name=\"_csrf\" value=\"", '"').to_string();
    (session, csrf)
}

/// Answers setup mode's pages in `home`, listening on `port`, for the site
/// in `wordpress`.
fn through_the_wizard(home: &std::path::Path, port: u16, wordpress: &std::path::Path) {
    let (session, csrf) = to_the_last_step(home, port, wordpress);
    let sent = format!("_csrf={csrf}&MODE=shadow&PORT={port}");
    let page = http_form(port, "POST", "/installation/step-3", &session, &sent);
    assert!(page.contains("<h1>HyScribe is set up</h1>"), "{page}");
}

/// Drops every table of `wordpress_saves`, the scratch database.
pub(crate) fn empty_saves() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        use sqlx::{Connection as _, Row as _};
        let mut conn = saves_connection().await;
        let sql = "SELECT TABLE_NAME AS name FROM information_schema.TABLES \
                   WHERE TABLE_SCHEMA = DATABASE()";
        for row in sqlx::raw_sql(sql).fetch_all(&mut conn).await.unwrap() {
            let name = String::from_utf8(row.get::<Vec<u8>, _>("name")).unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP TABLE {name}")))
                .execute(&mut conn)
                .await
                .unwrap();
        }
        conn.close().await.unwrap();
    });
}

async fn saves_connection() -> sqlx::MySqlConnection {
    use sqlx::Connection as _;
    let db = hyscribe_testkit::fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database("wordpress_saves")
        .username(&db.user)
        .password(db.password.expose())
        .charset("utf8mb4");
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    // A table a test left locked fails the test, not waits for ever.
    let wait = sqlx::raw_sql("SET SESSION lock_wait_timeout = 30");
    wait.execute(&mut conn).await.unwrap();
    conn
}

/// The first column of the first row `sql` gives over `wordpress_saves`.
pub(crate) async fn saves_value(sql: &str) -> Option<String> {
    use sqlx::Row as _;
    let mut conn = saves_connection().await;
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_all(&mut conn)
        .await
        .unwrap();
    let bytes = rows.first()?.try_get_unchecked::<Option<Vec<u8>>, _>(0);
    bytes
        .unwrap()
        .map(|bytes| String::from_utf8(bytes).unwrap())
}

/// [`saves_value`] outside a runtime.
pub(crate) fn saves_scalar(sql: &str) -> Option<String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(saves_value(sql))
}

/// GOALS.md S4: the wizard goes from an empty database to a running site in
/// under five minutes. Setup mode installs a new site through its pages, and
/// the same process then answers its home page with 200.
#[test]
fn the_new_site_wizard_reaches_a_home_page_within_s4_s_time() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    empty_saves();
    let started = std::time::Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("hyscribe");
    std::fs::create_dir(&home).unwrap();
    let port = site_port(&home);
    let env: HashMap<String, String> = site_env(&home)
        .into_iter()
        .filter(|(key, _)| !key.starts_with("DB_"))
        .collect();
    let service = |command: &str| {
        let args = ["service", command];
        run_as(&args, env.clone(), &home, USER, child_server())
    };
    let begun = service("start");
    assert_eq!(begun.code, 0, "{}", begun.err);
    let (session, csrf) = wizard_session(&home, port);
    let page = http_form(
        port,
        "POST",
        "/installation/step-2",
        &session,
        &format!("_csrf={csrf}&new=1"),
    );
    assert!(page.contains("location: /installation/step-3"), "{page}");
    let page = http_form(port, "GET", "/installation/step-3", &session, "");
    assert!(page.contains("name=\"weblog_title\""), "{page}");
    assert!(!page.contains("Shadow mode"), "{page}");
    let db = hyscribe_testkit::fixture_database();
    let fields = [
        ("_csrf", csrf.as_str()),
        ("DB_NAME", "wordpress_saves"),
        ("DB_USER", db.user.as_str()),
        ("DB_PASSWORD", db.password.expose()),
        ("DB_HOST", db.host.as_str()),
        ("DB_PORT", &db.port.to_string()),
        ("weblog_title", "A New Site"),
        ("user_name", "owner"),
        ("admin_password", "correct horse battery"),
        ("admin_password2", "correct horse battery"),
        ("admin_email", "owner@example.org"),
        ("site_address", &format!("http://127.0.0.1:{port}")),
        ("PORT", &port.to_string()),
    ];
    let sent: Vec<String> = fields
        .iter()
        .map(|(name, value)| {
            let value = hyscribe_phpser::urlencode(value.as_bytes());
            format!("{name}={}", String::from_utf8(value).unwrap())
        })
        .collect();
    let page = http_form(
        port,
        "POST",
        "/installation/step-3",
        &session,
        &sent.join("&"),
    );
    assert!(page.contains("<h1>HyScribe is set up</h1>"), "{page}");
    assert!(
        page.contains("tables and first content in wordpress_saves"),
        "{page}"
    );
    assert!(!page.contains("shown once"), "{page}");
    logged(
        &home,
        &format!("in primary mode, listening on http://127.0.0.1:{port}"),
    );
    let page = http_get(port, "/");
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(page.contains("A New Site"), "{page}");
    assert!(page.contains("Hello world!"), "{page}");
    // The first post is at its pretty URL, which answers too.
    let prefix = format!("href=\"http://127.0.0.1:{port}/");
    let link = page
        .split(&prefix)
        .skip(1)
        .find_map(|rest| {
            rest.split('"')
                .next()
                .filter(|p| p.ends_with("/hello-world/"))
        })
        .unwrap_or_else(|| panic!("no pretty link to the first post in {page}"));
    let parts: Vec<&str> = link.trim_end_matches('/').split('/').collect();
    let digits = |part: &str, n: usize| part.len() == n && part.bytes().all(|b| b.is_ascii_digit());
    assert!(
        matches!(parts[..], [y, m, d, "hello-world"] if digits(y, 4) && digits(m, 2) && digits(d, 2)),
        "{link}"
    );
    let post = http_get(port, &format!("/{link}"));
    assert!(post.starts_with("HTTP/1.1 200 OK"), "{post}");
    assert!(post.contains("Welcome to WordPress."), "{post}");
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5 * 60), "{took:?}");
    assert_eq!(service("stop").code, 0);
    empty_saves();
}

/// Uploads go to `UPLOADS_DIR`, else to `uploads/` in the installation's folder.
#[test]
fn uploads_go_to_their_folder() {
    let keys = |extra: &[(&str, &str)]| {
        let mut keys = vec![("DB_NAME", "wordpress"), ("DB_USER", "wp")];
        keys.extend_from_slice(extra);
        let keys = keys.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        hyscribe_config::from_map(&keys.collect()).unwrap()
    };
    let home = std::path::Path::new("/opt/hyscribe");
    let new = uploads_dir(&keys(&[]), home);
    assert_eq!(new, home.join("uploads"));
    let existing = uploads_dir(&keys(&[("UPLOADS_DIR", "/srv/site/uploads")]), home);
    assert_eq!(existing, std::path::Path::new("/srv/site/uploads"));
}

/// The test extension, built from source as `hyscribe-ext`'s tests build it.
#[allow(dead_code, reason = "only its component is used here")]
#[path = "../../hyscribe-ext/tests/guest/mod.rs"]
pub(crate) mod guest;

/// An option that gives control over the site is warned of under its line,
/// at the install and in the listing, decided or not.
#[test]
fn plugin_grants_warn_of_options_that_control_the_site() {
    let home = tempfile::tempdir().unwrap();
    let manifest = include_str!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let manifest = manifest.replacen("options = [\"ext\",", "options = [\"ext\", \"home\",", 1);
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.path().join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let installed = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(installed.code, 0, "{}", installed.err);
    let warning = "Warning: Writing home moves the site's address, which can send every visitor to another site.\n";
    let asked = format!("\n  capabilities.options:home: Options, home\n    {warning}");
    assert!(installed.out.contains(&asked), "{}", installed.out);
    for (more, state) in [(&[][..], "pending "), (&["--approve-all"], "approved")] {
        let args = [&["plugin", "grants", "hyscribe-test"], more].concat();
        let listed = run_with(&args, &[], home.path());
        assert_eq!(listed.code, 0, "{}", listed.err);
        let line =
            format!("\n{state} capabilities.options:home: Options, home\n         {warning}");
        assert!(listed.out.contains(&line), "{}", listed.out);
        assert_eq!(listed.out.matches("Warning: ").count(), 1, "{}", listed.out);
    }
}

/// A page's permission is approved for the page the operator names, which
/// the listing shows; without one it is approved for no page, and a page
/// that is not an ID is refused.
#[test]
fn plugin_grants_bind_a_page() {
    let home = tempfile::tempdir().unwrap();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.path().join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let installed = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(installed.code, 0, "{}", installed.err);
    let grants = |args: &[&str]| {
        let args = [&["plugin", "grants", "hyscribe-test"], args].concat();
        run_with(&args, &[], home.path())
    };
    let item = "templates.pages:ext_shop_page";
    let words = "Pages whose template it may take over, the page the option ext_shop_page holds, once you approve it";
    let pending = grants(&[]);
    assert!(
        pending
            .out
            .contains(&format!("\npending  {item}: {words}\n")),
        "{}",
        pending.out
    );
    for page in ["x", "0", "012", ""] {
        let refused = grants(&["--approve", &format!("{item}={page}")]);
        assert_eq!(refused.code, 1, "{page}");
        assert_eq!(refused.err, format!("error: {page} is not a page ID\n"));
    }
    // Only a page item takes a page: another's `=` is part of its name.
    let other = grants(&["--approve", "hooks=5"]);
    assert_eq!(other.code, 1);
    assert_eq!(
        other.err,
        "error: hooks=5 is not a permission hyscribe-test asks for\n"
    );
    let bound = grants(&["--approve", &format!("{item}=12")]);
    assert_eq!(bound.code, 0, "{}", bound.err);
    assert!(
        bound
            .out
            .contains(&format!("\napproved for page 12 {item}: {words}\n")),
        "{}",
        bound.out
    );
    // Approving it again with no page approves it for none.
    let none = grants(&["--approve", item]);
    assert!(
        none.out
            .contains(&format!("\napproved for page 0 {item}: ")),
        "{}",
        none.out
    );
    // A list approves every page item for none, and another approval keeps it.
    let rebound = grants(&["--approve", &format!("{item}=13")]);
    assert!(
        rebound
            .out
            .contains(&format!("\napproved for page 13 {item}: ")),
        "{}",
        rebound.out
    );
    let other = grants(&["--approve", "hooks"]);
    assert!(
        other
            .out
            .contains(&format!("\napproved for page 13 {item}: ")),
        "{}",
        other.out
    );
    let list = grants(&["--approve", "templates.pages:*"]);
    assert!(
        list.out
            .contains(&format!("\napproved for page 0 {item}: ")),
        "{}",
        list.out
    );
    // Refused, it has no page.
    let refused = grants(&["--refuse", item]);
    assert!(
        refused.out.contains(&format!("\nrefused  {item}: ")),
        "{}",
        refused.out
    );
}

/// `plugin grants` lists where each permission stands and decides them as
/// asked: names, every name of a list, every pending one, or the optional
/// ones refused; what it cannot decide changes nothing.
#[test]
fn plugin_grants() {
    let home = tempfile::tempdir().unwrap();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.path().join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let installed = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(installed.code, 0, "{}", installed.err);
    let grants = |args: &[&str]| {
        let args = [&["plugin", "grants"], args].concat();
        run_with(&args, &[], home.path())
    };
    let listed = grants(&["hyscribe-test"]);
    assert_eq!(listed.code, 0, "{}", listed.err);
    assert!(
        listed
            .out
            .contains("\npending  hooks: Hooks, its actions, filters and shortcodes\n"),
        "{}",
        listed.out
    );
    assert!(
        listed
            .out
            .ends_with("\nIt does not run until its permissions are decided.\n"),
        "{}",
        listed.out
    );
    let options = grants(&[
        "hyscribe-test",
        "--approve",
        "capabilities.options:*",
        "hooks",
    ]);
    assert_eq!(options.code, 0, "{}", options.err);
    assert!(options.out.starts_with("Decided "), "{}", options.out);
    assert!(
        options
            .out
            .contains("\napproved capabilities.options:ext: Options, ext\n"),
        "{}",
        options.out
    );
    assert!(
        options.out.contains("\napproved hooks: Hooks,"),
        "{}",
        options.out
    );
    assert!(
        options
            .out
            .contains("\npending  capabilities.mail: Mail, wp_mail()\n"),
        "{}",
        options.out
    );
    let rest = grants(&[
        "hyscribe-test",
        "--refuse",
        "capabilities.mail",
        "--refuse-optional",
        "--approve",
        "http.hosts:api.test",
    ]);
    assert_eq!(rest.code, 0, "{}", rest.err);
    assert!(
        rest.out
            .contains("\nrefused  capabilities.mail: Mail, wp_mail()\n"),
        "{}",
        rest.out
    );
    assert!(
        rest.out
            .contains("\napproved http.hosts:api.test: Sends requests to, api.test\n"),
        "{}",
        rest.out
    );
    assert!(!rest.out.contains("\npending "), "{}", rest.out);
    assert!(!rest.out.contains("It does not run"), "{}", rest.out);
    let all = grants(&[
        "hyscribe-test",
        "--approve-all",
        "--approve",
        "capabilities.mail",
    ]);
    assert!(
        all.out.contains("\napproved capabilities.mail: "),
        "{}",
        all.out
    );
    let both = grants(&["hyscribe-test", "--approve-all", "--refuse-optional"]);
    assert_eq!(both.code, 2);
    assert!(
        both.err.starts_with(
            "error: the argument '--approve-all' cannot be used with '--refuse-optional'"
        ),
        "{}",
        both.err
    );
    let unknown = grants(&["hyscribe-test", "--approve", "capabilities.options:nothing"]);
    assert_eq!(unknown.code, 1);
    assert_eq!(
        unknown.err,
        "error: capabilities.options:nothing is not a permission hyscribe-test asks for\n"
    );
    let missing = grants(&["other"]);
    assert_eq!(
        (missing.code, missing.err.as_str()),
        (1, "error: other is not an installed plugin\n")
    );
    std::fs::write(home.path().join("plugins/hyscribe-test/grants.txt"), "x").unwrap();
    let unread = grants(&["hyscribe-test"]);
    assert!(
        unread
            .out
            .contains("grants.txt does not read: every permission counts as refused.\n"),
        "{}",
        unread.out
    );
    let all = "refused.\nApproving hooks approves every hook and shortcode of this version, those refused or left undecided before among them.\n";
    assert!(unread.out.contains(all), "{}", unread.out);
    // Decided for the manifest listed alone: another came in since.
    let plugins = home.path().join("plugins");
    let folder = (plugins.as_path(), Kind::Plugin);
    let listed = hyscribe_ext::installed::read(&plugins, "hyscribe-test", Kind::Plugin).unwrap();
    let own = plugins.join("hyscribe-test/hyscribe.ext.toml");
    let text = std::fs::read_to_string(&own).unwrap();
    std::fs::write(&own, text.replace("0.1.0", "0.1.1")).unwrap();
    let asked = Granting {
        approve: vec!["hooks".into()],
        ..Granting::default()
    };
    let stale = granted(folder, &listed, &asked).unwrap_err();
    assert_eq!(stale, hyscribe_ext::decisions::STALE);
    let record = std::fs::read_to_string(plugins.join("hyscribe-test/grants.txt")).unwrap();
    assert_eq!(record, "x");
    std::fs::write(&own, text).unwrap();
    // A decision writes the file anew.
    let decided = grants(&["hyscribe-test", "--approve", "hooks"]);
    assert_eq!(decided.code, 0, "{}", decided.err);
    assert!(!decided.out.contains("does not read"), "{}", decided.out);
    // A host the operator names, which the manifest does not list, is
    // kept and listed beside the permissions, and refused the same way.
    let hosts = grants(&[
        "hyscribe-test",
        "--approve",
        "http.dynamic-hosts",
        "http.hosts:hooks.example",
    ]);
    assert_eq!(hosts.code, 0, "{}", hosts.err);
    assert!(
        hosts
            .out
            .contains("\napproved http.hosts:hooks.example: Sends requests to, hooks.example\n"),
        "{}",
        hosts.out
    );
    let visitors = grants(&[
        "hyscribe-test",
        "--approve",
        "http.redirect_hosts:files.example",
    ]);
    assert!(
        visitors.out.contains(
            "\napproved http.redirect_hosts:files.example: Sends visitors to, files.example\n"
        ),
        "{}",
        visitors.out
    );
    let refused = grants(&["hyscribe-test", "--refuse", "http.hosts:hooks.example"]);
    assert!(
        refused
            .out
            .contains("\nrefused  http.hosts:hooks.example: Sends requests to, hooks.example\n"),
        "{}",
        refused.out
    );
    let bad = grants(&["hyscribe-test", "--approve", "http.hosts:Hooks Example"]);
    assert_eq!(bad.code, 1, "{}", bad.err);
    assert!(
        decided.out.contains("\npending  capabilities.mail: "),
        "{}",
        decided.out
    );
    // A permission it requires is marked so; pending, it does not run.
    let manifest = String::from_utf8(manifest.to_vec()).unwrap();
    let requiring = manifest
        .replacen(
            "sdk = \"0.10\"",
            "sdk = \"0.10\"\nrequires = [\"capabilities.mail\"]",
            1,
        )
        .replacen("version = \"0.1.0\"", "version = \"0.2.0\"", 1);
    assert!(requiring.contains("0.2.0") && requiring.contains("requires"));
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", requiring.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.path().join("hyscribe-test-0.2.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let updated = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(updated.code, 0, "{}", updated.err);
    let listed = grants(&["hyscribe-test"]);
    assert!(
        listed
            .out
            .contains("\npending  capabilities.mail, required: Mail, wp_mail()\n"),
        "{}",
        listed.out
    );
    assert!(
        listed.out.ends_with(
            "\nIt does not run: capabilities.mail is required: the extension does not run without it.\n"
        ),
        "{}",
        listed.out
    );
}

/// `plugin install` unpacks a local package into `plugins/`, and refuses
/// root, a file it cannot read and a package it does not take.
#[test]
fn plugin_install() {
    let home = tempfile::tempdir().unwrap();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.path().join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, &package).unwrap();
    let path = file.to_str().unwrap();
    let unsigned = run_with(&["plugin", "install", path], &[], home.path());
    assert_eq!(unsigned.code, 1);
    let why = format!(
        "error: no signature {path}.minisig beside it; a package without a signature this site trusts installs only with --unsigned\n"
    );
    assert_eq!(unsigned.err, why);
    let newer = hyscribe_testkit::hyx::importing("0.11.0", "unknown");
    let incompatible = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", &newer, true),
    ]);
    std::fs::write(&file, incompatible).unwrap();
    let refused = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(refused.code, 1);
    assert!(
        refused
            .err
            .contains("built for SDK 0.11.0, this HyScribe supports up to SDK 0.10")
    );
    std::fs::write(&file, package).unwrap();
    let output = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!((output.code, output.err.as_str()), (0, ""));
    assert!(
        output.out.starts_with(&format!(
            "Installed HyScribe Test 0.1.0 into plugins/hyscribe-test/, standing in for hyscribe-test/hyscribe-test.php, unsigned (no signature {path}.minisig beside it).\nIt asks for:\n  admin.bar_nodes:ext-bar: Admin bar items it adds, ext-bar\n"
        )),
        "{}",
        output.out
    );
    assert!(
        output.out.ends_with("\nDecide its permissions with `hyscribe plugin grants hyscribe-test` or on its Permissions screen, and activate it from the Plugins screen.\n"),
        "{}",
        output.out
    );
    assert!(
        home.path()
            .join("plugins/hyscribe-test/extension.wasm")
            .is_file()
    );
    assert!(
        home.path()
            .join("packages/hyscribe-test-0.1.0.hyx")
            .is_file()
    );
    // An older version over a newer one installs, with a warning.
    let text = std::str::from_utf8(manifest).unwrap();
    for (version, warned) in [("0.10.0", ""), ("0.9.9-rc1", "0.10.0"), ("0.9.9", "")] {
        let text = text.replace("version = \"0.1.0\"", &format!("version = \"{version}\""));
        let other = hyscribe_testkit::hyx::zip(&[
            ("hyscribe.ext.toml", text.as_bytes(), true),
            ("extension.wasm", guest::component(), true),
        ]);
        std::fs::write(&file, other).unwrap();
        let output = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
        let warning = match warned {
            "" => String::new(),
            newer => format!("Warning: {version} is older than {newer}, which it replaced.\n"),
        };
        let expected = format!("{warning}Installed HyScribe Test {version} into ");
        assert!(output.out.starts_with(&expected), "{}", output.out);
    }
    let root = run_as(
        &["plugin", "install", path],
        HashMap::new(),
        home.path(),
        0,
        child_server(),
    );
    assert_eq!(root.code, 1);
    assert!(root.err.contains("refusing to run as root"));
    let gone = home.path().join("gone.hyx");
    let missing = run_with(
        &["plugin", "install", gone.to_str().unwrap()],
        &[],
        home.path(),
    );
    assert_eq!(missing.code, 1);
    assert!(
        missing.err.starts_with("error: cannot read "),
        "{}",
        missing.err
    );
    // One byte more than a package may hold is read, and refused.
    std::fs::File::create(&file)
        .unwrap()
        .set_len(hyscribe_ext::hyx::MAX_TOTAL + 1)
        .unwrap();
    let large = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert!(large.err.contains("a package is at most"), "{}", large.err);
    std::fs::write(&file, "not a package").unwrap();
    let refused = run_with(&["plugin", "install", "--unsigned", path], &[], home.path());
    assert_eq!(
        (refused.code, refused.err.as_str()),
        (1, "error: not a zip archive\n")
    );
}

/// `plugin install` takes a package whose signature beside it verifies
/// with a key `EXTENSION_TRUSTED_KEYS` lists, or with a key of the kept
/// registry key list, applying the kept index's revocations; anything else
/// needs `--unsigned` (ADR 0024).
#[test]
fn plugin_install_signatures() {
    use hyscribe_testkit::minisign::{Key, key_list, sign_keys};
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let sha = hyscribe_ext::signature::sha256(&package);
    let file = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, &package).unwrap();
    let path = file.to_str().unwrap();
    let minisig = home.join("hyscribe-test-0.1.0.hyx.minisig");
    let claim = format!(
        "hyscribe-package id=hyscribe-test version=0.1.0 sdk=0.10 sha256={sha} signed=1800000000"
    );
    let sign = |seed: u8, comment: &str| {
        std::fs::write(&minisig, Key(seed).sign(&package, comment)).unwrap();
    };
    let install = |env: &[(&str, &str)], unsigned: bool| {
        let args: &[&str] = if unsigned {
            &["plugin", "install", "--unsigned", path]
        } else {
            &["plugin", "install", path]
        };
        let output = run_with(args, env, home);
        if output.code == 0 {
            output.out
        } else {
            output.err
        }
    };
    let origin = || std::fs::read_to_string(home.join("plugins/hyscribe-test/origin.txt")).unwrap();
    let tail = "; a package without a signature this site trusts installs only with --unsigned\n";
    // An operator's key.
    sign(7, &claim);
    let keys = format!(" , {}, {}", Key(5).public(), Key(7).public());
    let site = |keys: &'static str| {
        [
            ("DB_NAME", "x"),
            ("DB_USER", "x"),
            ("EXTENSION_TRUSTED_KEYS", keys),
        ]
    };
    let keys: &'static str = Box::leak(keys.into_boxed_str());
    let trusted = install(&site(keys), false);
    let by = format!(
        "signed by key {}, which EXTENSION_TRUSTED_KEYS trusts",
        Key(7).id()
    );
    assert!(trusted.contains(&by), "{trusted}");
    assert_eq!(origin(), format!("trusted {} {sha}\n", Key(7).id()));
    let bad = install(&site("RWQx"), false);
    assert_eq!(
        bad,
        format!("error: EXTENSION_TRUSTED_KEYS: RWQx is not a minisign public key{tail}")
    );
    let other = claim.replace(&sha, &"0".repeat(64));
    sign(7, &other);
    let moved = install(&site(keys), false);
    assert_eq!(
        moved,
        format!("error: its signature is of another package{tail}")
    );
    let anyway = install(&site(keys), true);
    let broken = install(&[("DB_NAME", "x")], false);
    assert_eq!(broken, format!("error: DB_USER is not set{tail}"));
    assert!(
        anyway.contains("unsigned (its signature is of another package)"),
        "{anyway}"
    );
    assert_eq!(origin(), format!("unsigned {sha}\n"));
    // A key of the registry's key list, kept in registry/.
    sign(10, &claim);
    let none = install(&[], false);
    assert!(
        none.starts_with("error: no key list is kept in registry/"),
        "{none}"
    );
    let now = crate::signed::now();
    let registry = home.join("registry");
    std::fs::create_dir(&registry).unwrap();
    let online = [
        (
            &Key(10),
            r#""packages""#,
            1_800_000_000 - 100,
            1_800_000_000 + 100,
        ),
        (&Key(11), r#""index""#, now - 1_000, now + 1_000),
    ];
    let list = key_list(1, now + 1_000, &online, &[]);
    std::fs::write(registry.join("keys.json"), &list).unwrap();
    for (n, signature) in sign_keys(&list, 1, now + 1_000, &[&Key(1), &Key(3)])
        .iter()
        .enumerate()
    {
        std::fs::write(
            registry.join(format!("keys.json.{}.minisig", n + 1)),
            signature,
        )
        .unwrap();
    }
    let without = install(&[], false);
    assert!(
        without.starts_with("error: no index is kept in registry/"),
        "{without}"
    );
    let index = |serial: u32, revoked: &str| {
        format!(
            r#"{{"serial":{serial},"expires":{},"extensions":[],"revoked":[{revoked}]}}"#,
            now + 1_000
        )
    };
    let comment = |serial: u32| format!("hyscribe-index serial={serial} expires={}", now + 1_000);
    let first = index(1, "");
    std::fs::write(registry.join("index.json"), &first).unwrap();
    std::fs::write(
        registry.join("index.json.minisig"),
        Key(11).sign(first.as_bytes(), &comment(1)),
    )
    .unwrap();
    let signed = install(&[], false);
    let by = format!("signed by the registry's key {}", Key(10).id());
    assert!(signed.contains(&by), "{signed}");
    assert_eq!(origin(), format!("signed {} {sha}\n", Key(10).id()));
    sign(10, &claim.replace("signed=1800000000", "signed=1800000101"));
    let late = install(&[], false);
    let window = format!(
        "error: key {} could not sign at 1800000101{tail}",
        Key(10).id()
    );
    assert_eq!(late, window);
    sign(10, "timestamp:1");
    let unnamed = install(&[], false);
    assert_eq!(
        unnamed,
        format!("error: its signature's trusted comment names no package{tail}")
    );
    // The index revokes the version: the installed plugin, and the install.
    let index = index(
        2,
        &format!(r#"{{"id":"hyscribe-test","version":"0.1.0","sha256":"{sha}","reason":"CVE-1"}}"#),
    );
    std::fs::write(registry.join("index.json"), &index).unwrap();
    std::fs::write(registry.join("index.json.minisig"), "x").unwrap();
    sign(10, &claim);
    let bad_index = install(&[], false);
    let expected = "error: index.json: a signature file has four lines";
    assert!(bad_index.starts_with(expected), "{bad_index}");
    std::fs::write(
        registry.join("index.json.minisig"),
        Key(11).sign(index.as_bytes(), &comment(2)),
    )
    .unwrap();
    let plugin = home.join("plugins/hyscribe-test");
    let mode = |mode| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&plugin, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0o555);
    let unmarked = install(&[], false);
    mode(0o755);
    assert!(
        unmarked.starts_with("error: cannot mark hyscribe-test revoked: "),
        "{unmarked}"
    );
    let revoked = install(&[], false);
    assert_eq!(
        revoked,
        format!("error: hyscribe-test 0.1.0 is revoked: CVE-1{tail}")
    );
    let marked = origin();
    assert!(marked.starts_with(&format!("signed {} {sha}\nrevoked ", Key(10).id())));
    assert!(marked.ends_with(" CVE-1\n"), "{marked}");
    // A key list that does not verify, and signature files that do not read.
    std::fs::write(registry.join("keys.json.1.minisig"), "x").unwrap();
    let unsigned_list = install(&[], false);
    let expected = format!("error: keys.json is not signed by two of the root keys{tail}");
    assert_eq!(unsigned_list, expected);
    std::fs::write(&minisig, "x").unwrap();
    let unread = install(&[], false);
    assert_eq!(
        unread,
        format!("error: {path}.minisig: a signature file has four lines{tail}")
    );
    std::fs::remove_file(&minisig).unwrap();
    std::fs::create_dir(&minisig).unwrap();
    let folder = install(&[], false);
    assert!(
        folder.starts_with(&format!("error: cannot read {path}.minisig: ")),
        "{folder}"
    );
}

/// `plugin delete` removes an installed plugin that `active_plugins` does
/// not name, and otherwise changes nothing.
#[test]
fn plugin_delete() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let active = |value: &str| {
        let value = value.replace('\'', "''");
        saves_with(&[format!(
            "UPDATE wp_options SET option_value = '{value}' WHERE option_name = 'active_plugins'"
        )]);
    };
    active("a:0:{}");
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let delete = |id: &str, extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.insert("MODE".into(), "primary".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&["plugin", "delete", id], env, home, USER, child_server())
    };
    let install = || {
        let output = run_with(&["plugin", "install", "--unsigned", path], &[], home);
        assert_eq!(output.code, 0);
        let approved = ["plugin", "grants", "hyscribe-test", "--approve-all"];
        assert_eq!(run_with(&approved, &[], home).code, 0);
    };
    let folder = home.join("plugins/hyscribe-test");
    let kept = home.join("packages/hyscribe-test-0.1.0.hyx");
    install();
    let package_bytes = std::fs::read(&kept).unwrap();
    let untouched = |why: &str| {
        assert!(folder.is_dir() && kept.is_file(), "{why}");
    };
    let refused = |id: &str, extra: &[(&str, &str)], message: &str| {
        let output = delete(id, extra);
        assert_eq!(output.code, 1, "{message}");
        assert!(output.err.contains(message), "{}", output.err);
    };
    let root = run_as(
        &["plugin", "delete", "hyscribe-test"],
        site_env(home),
        home,
        0,
        child_server(),
    );
    assert!(root.err.contains("refusing to run as root"), "{}", root.err);
    refused("../x", &[], "is not a plugin id");
    refused("other", &[], "other is not installed");
    untouched("refusals before the database");
    let none = run_with(&["plugin", "delete", "hyscribe-test"], &[], home);
    assert_eq!(none.err, "error: no configuration: run ./hyscribe setup\n");
    refused(
        "hyscribe-test",
        &[("DB_PORT", "1")],
        "cannot read active_plugins",
    );
    untouched("no configuration, no database");
    active("a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}");
    refused("hyscribe-test", &[], "is active: deactivate it");
    untouched("active");
    active("not a list");
    refused("hyscribe-test", &[], "active_plugins is not a list");
    untouched("active_plugins unreadable");
    active("a:2:{i:0;i:5;i:1;s:11:\"other/x.php\";}");
    let done = delete("hyscribe-test", &[]);
    assert_eq!((done.code, done.err.as_str()), (0, ""));
    assert_eq!(
        done.out,
        "Deleted plugins/hyscribe-test/ and 1 kept package(s).\n"
    );
    assert!(!folder.exists() && !kept.exists());
    // An option that is not there names no plugin.
    saves_with(&["DELETE FROM wp_options WHERE option_name = 'active_plugins'".to_string()]);
    install();
    assert_eq!(delete("hyscribe-test", &[]).code, 0);
    assert!(!folder.exists() && !kept.exists());
    // A `plugins` that is no folder cannot be locked, so nothing is deleted.
    let odd = tempfile::tempdir().unwrap();
    std::fs::write(odd.path().join("plugins"), "").unwrap();
    let locked = run_with(&["plugin", "delete", "hyscribe-test"], &[], odd.path());
    assert_eq!(locked.code, 1);
    assert!(
        locked.err.starts_with("error: cannot lock "),
        "{}",
        locked.err
    );
    // Only a kept package left: no folder is claimed deleted.
    std::fs::write(&kept, &package_bytes).unwrap();
    let done = delete("hyscribe-test", &[]);
    assert_eq!(
        (done.code, done.out.as_str()),
        (
            0,
            "There was no plugins/hyscribe-test/; removed 1 kept package(s).\n"
        ),
        "{}",
        done.err
    );
    assert!(!kept.exists());
}

/// The test theme's package: `guest/build.sh theme` built its component.
fn theme_package(manifest: &str) -> Vec<u8> {
    hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest.as_bytes(), true),
        ("extension.wasm", guest::theme(), true),
    ])
}

const THEME: &str = include_str!("../../hyscribe-ext/guest/theme/hyscribe.ext.toml");

/// `hyscribe theme install` takes the same signature rules as the plugin's,
/// installs into `themes/` with its kept package under `packages/themes/`,
/// refuses a plugin package by naming the other command, refuses a built in
/// id, and never activates: the last line points at the Themes screen.
#[test]
fn theme_install() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("hyscribe-theme-0.1.0.hyx");
    std::fs::write(&file, theme_package(THEME)).unwrap();
    let path = file.to_str().unwrap();
    let install = |args: &[&str]| run_with(args, &[], home);
    let refused = install(&["theme", "install", path]);
    assert_eq!(refused.code, 1);
    assert!(
        refused.err.contains("installs only with --unsigned"),
        "{}",
        refused.err
    );
    let done = install(&["theme", "install", "--unsigned", path]);
    assert_eq!(done.code, 0, "{}", done.err);
    assert!(
        done.out.starts_with(
            "Installed theme hyscribe-theme 0.1.0 into themes/hyscribe-theme/, unsigned ("
        ),
        "{}",
        done.out
    );
    // What it asks for is told as the registry's plugin install tells it.
    assert!(
        done.out.contains("\nIt asks for:\n  Options: ext_note\n  Actions: ")
            && done
                .out
                .contains("\n  Filters: body_class, customize_dynamic_partial_args, customize_partial_render, customize_partial_render_hyscribe_dynamic, customize_render_partials_response, customize_sanitize_hyscribe_text, customize_sanitize_hyscribe_typed, customize_validate_hyscribe_text, excerpt_more, ext_theme, ext_theme_head, sanitize_option_ext_note\n"),
        "{}",
        done.out
    );
    assert!(
        done.out
            .ends_with("Activate it from the Themes screen, which approves what it asks for.\n"),
        "{}",
        done.out
    );
    let folder = home.join("themes/hyscribe-theme");
    assert!(folder.is_dir() && folder.join("extension.wasm").is_file());
    assert!(
        home.join("packages/themes/hyscribe-theme-0.1.0.hyx")
            .is_file()
    );
    // A plugin package is the other command's, each way.
    let plugin = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(
        &plugin,
        hyscribe_testkit::hyx::zip(&[
            (
                "hyscribe.ext.toml",
                include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml"),
                true,
            ),
            ("extension.wasm", guest::component(), true),
        ]),
    )
    .unwrap();
    let plugin = plugin.to_str().unwrap();
    let wrong = install(&["theme", "install", "--unsigned", plugin]);
    assert!(
        wrong
            .err
            .contains("a plugin package: install it with hyscribe plugin install"),
        "{}",
        wrong.err
    );
    let wrong = install(&["plugin", "install", "--unsigned", path]);
    assert!(
        wrong
            .err
            .contains("a theme package: install it with hyscribe theme install"),
        "{}",
        wrong.err
    );
    // A theme built into the binary keeps its id, and a component that does
    // not load leaves nothing.
    let taken = theme_package(&THEME.replace("id = \"hyscribe-theme\"", "id = \"ipsum\""));
    let taken_file = home.join("ipsum.hyx");
    std::fs::write(&taken_file, taken).unwrap();
    let taken = install(&[
        "theme",
        "install",
        "--unsigned",
        taken_file.to_str().unwrap(),
    ]);
    assert!(
        taken.err.contains("ipsum is a theme built into the binary"),
        "{}",
        taken.err
    );
    assert!(!home.join("themes/ipsum").exists());
    let broken = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", THEME.as_bytes(), true),
        ("extension.wasm", b"\0asm", true),
    ]);
    let broken_file = home.join("broken.hyx");
    std::fs::write(&broken_file, broken).unwrap();
    let broken = install(&[
        "theme",
        "install",
        "--unsigned",
        broken_file.to_str().unwrap(),
    ]);
    assert!(
        broken.err.contains("the component does not load"),
        "{}",
        broken.err
    );
    assert_eq!(broken.code, 1);
    let root = run_as(
        &["theme", "install", "--unsigned", path],
        site_env(home),
        home,
        0,
        child_server(),
    );
    assert!(root.err.contains("refusing to run as root"), "{}", root.err);
}

/// `hyscribe theme grants` decides a theme's permissions as `plugin grants`
/// does a plugin's, and an update of either lists the hooks it added until
/// each is decided, `--approve-all` and `<list>:*` included.
#[test]
fn an_update_s_hooks_are_listed_and_decided() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let run = |args: &[&str]| {
        let done = run_with(args, &[], home);
        assert_eq!(done.code, 0, "{}", done.err);
        done.out
    };
    let plugin = include_str!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let plugin_package = |manifest: &str| {
        hyscribe_testkit::hyx::zip(&[
            ("hyscribe.ext.toml", manifest.as_bytes(), true),
            ("extension.wasm", guest::component(), true),
        ])
    };
    type Package<'a> = &'a dyn Fn(&str) -> Vec<u8>;
    let kinds: [(&str, &str, &str, Package<'_>); 2] = [
        ("plugin", "hyscribe-test", plugin, &plugin_package),
        ("theme", "hyscribe-theme", THEME, &theme_package),
    ];
    for (kind, id, manifest, package) in kinds {
        let put = |manifest: &str| {
            let file = home.join("package.hyx");
            std::fs::write(&file, package(manifest)).unwrap();
            run(&[kind, "install", "--unsigned", file.to_str().unwrap()])
        };
        let first = put(manifest);
        assert!(!first.contains("not decided yet"), "{first}");
        let listed = run(&[kind, "grants", id]);
        assert!(listed.contains("pending  hooks: Hooks, "), "{listed}");
        let undecided = "It does not run until its permissions are decided.\n";
        assert!(listed.ends_with(undecided), "{listed}");
        let all = run(&[kind, "grants", id, "--approve-all"]);
        assert!(!all.contains("\npending "), "{all}");
        let more = manifest.replace("actions = [", "actions = [\"ext_new\", \"ext_newer\", ");
        assert_ne!(more, manifest);
        let more = more.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
        let updated = put(&more);
        let waiting = "Of these 2 permission(s) are not decided yet, and withheld until they are:\n  hooks.added-action:ext_new: Actions an update added, ext_new\n  hooks.added-action:ext_newer: Actions an update added, ext_newer\n";
        assert!(updated.contains(waiting), "{updated}");
        assert!(
            updated.contains(&format!("`hyscribe {kind} grants {id}`")),
            "{updated}"
        );
        let refused = run(&[kind, "grants", id, "--refuse", "hooks.added-action:ext_new"]);
        let line = "\nrefused  hooks.added-action:ext_new: Actions an update added, ext_new\n";
        assert!(refused.contains(line), "{refused}");
        let line = "\npending  hooks.added-action:ext_newer: Actions an update added, ext_newer\n";
        assert!(refused.contains(line), "{refused}");
        // An approve-all decides the pending one alone.
        let all = run(&[kind, "grants", id, "--approve-all"]);
        assert!(
            all.contains("\napproved hooks.added-action:ext_newer: "),
            "{all}"
        );
        assert!(
            all.contains("\nrefused  hooks.added-action:ext_new: "),
            "{all}"
        );
        let list = run(&[kind, "grants", id, "--approve", "hooks.added-action:*"]);
        assert!(
            list.contains("\napproved hooks.added-action:ext_new: "),
            "{list}"
        );
        // The same version again asks nothing more.
        let again = put(&more);
        assert!(!again.contains("not decided yet"), "{again}");
        let missing = run_with(&[kind, "grants", "other"], &[], home);
        assert_eq!(
            missing.err,
            format!("error: other is not an installed {kind}\n")
        );
        let root = run_as(
            &[kind, "grants", id],
            site_env(home),
            home,
            0,
            child_server(),
        );
        assert!(root.err.contains("refusing to run as root"), "{}", root.err);
    }
}

/// `hyscribe plugin grants` tells of an earlier SDK's scripts on admin
/// screens as a note, and an update that asks for `[admin] scripts` lists
/// the item pending until it is decided.
#[test]
fn an_update_asking_for_admin_scripts_waits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let run = |args: &[&str]| {
        let done = run_with(args, &[], home);
        assert_eq!(done.code, 0, "{}", done.err);
        done.out
    };
    let put = |manifest: &str| {
        let file = home.join("package.hyx");
        let package = hyscribe_testkit::hyx::zip(&[
            ("hyscribe.ext.toml", manifest.as_bytes(), true),
            ("extension.wasm", guest::component(), true),
        ]);
        std::fs::write(&file, package).unwrap();
        run(&["plugin", "install", "--unsigned", file.to_str().unwrap()])
    };
    let words = "Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site.";
    let note = format!("Allowed without asking, as its SDK is older: {words}\n");
    let plugin = include_str!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let without = plugin.replacen("\nscripts = true\n", "\n", 1);
    assert_ne!(without, plugin);
    put(&without);
    let listed = run(&["plugin", "grants", "hyscribe-test", "--approve-all"]);
    assert!(
        !listed.contains("admin.scripts") && !listed.contains(&note),
        "{listed}"
    );
    let updated = put(&plugin.replace("version = \"0.1.0\"", "version = \"0.2.0\""));
    let waiting = format!("  admin.scripts: Scripts on admin screens, {words}\n");
    assert!(updated.contains(&waiting), "{updated}");
    let listed = run(&["plugin", "grants", "hyscribe-test"]);
    let pending = format!("\npending  admin.scripts: Scripts on admin screens, {words}\n");
    assert!(listed.contains(&pending), "{listed}");
    let approved = run(&[
        "plugin",
        "grants",
        "hyscribe-test",
        "--approve",
        "admin.scripts",
    ]);
    assert!(
        approved.contains("\napproved admin.scripts: "),
        "{approved}"
    );
    assert!(!approved.contains(&note), "{approved}");
    // An earlier SDK's manifest, whose component the test extension's is
    // not, read from the plugin's folder as the command reads it.
    let earlier = "[extension]\nkind = 'plugin'\nid = 'hyscribe-test'\nversion = '0.0.1'\nsdk = '0.9'\n\
        license = 'MIT'\nreplaces = 'hyscribe-test/hyscribe-test.php'\nname = 'Code'\n\
        [hooks]\nactions = ['admin_head']\n";
    std::fs::write(
        home.join("plugins/hyscribe-test/hyscribe.ext.toml"),
        earlier,
    )
    .unwrap();
    let listed = run(&["plugin", "grants", "hyscribe-test"]);
    assert!(listed.contains(&note), "{listed}");
    assert!(!listed.contains("admin.scripts"), "{listed}");
}

/// `hyscribe theme delete` reads the options `stylesheet` and `template`
/// and refuses the active theme and its parent, deleting nothing; it never
/// writes the database, and a plugin's kept package of the same id is not
/// its own.
#[test]
fn theme_delete() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let theme = |stylesheet: &str, template: &str| {
        let set = |name: &str, value: &str| {
            format!("UPDATE wp_options SET option_value = '{value}' WHERE option_name = '{name}'")
        };
        saves_with(&[set("stylesheet", stylesheet), set("template", template)]);
    };
    theme("twentytwentyfive", "twentytwentyfive");
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let file = home.join("hyscribe-theme-0.1.0.hyx");
    std::fs::write(&file, theme_package(THEME)).unwrap();
    let done = run_with(
        &["theme", "install", "--unsigned", file.to_str().unwrap()],
        &[],
        home,
    );
    assert_eq!(done.code, 0, "{}", done.err);
    // A plugin of the same id keeps its own kept package.
    let plugin_package = home.join("packages/hyscribe-theme-0.1.0.hyx");
    std::fs::write(&plugin_package, "theirs").unwrap();
    let delete = |id: &str, extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.insert("MODE".into(), "primary".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&["theme", "delete", id], env, home, USER, child_server())
    };
    let folder = home.join("themes/hyscribe-theme");
    let refused = |id: &str, extra: &[(&str, &str)], message: &str| {
        let output = delete(id, extra);
        assert_eq!(output.code, 1, "{message}");
        assert!(output.err.contains(message), "{}", output.err);
        assert!(folder.is_dir(), "{message} deleted the folder");
    };
    let root = run_as(
        &["theme", "delete", "hyscribe-theme"],
        site_env(home),
        home,
        0,
        child_server(),
    );
    assert!(root.err.contains("refusing to run as root"), "{}", root.err);
    refused("../x", &[], "is not a theme id");
    refused("other", &[], "other is not installed");
    let none = run_with(&["theme", "delete", "hyscribe-theme"], &[], home);
    assert_eq!(none.err, "error: no configuration: run ./hyscribe setup\n");
    refused(
        "hyscribe-theme",
        &[("DB_PORT", "1")],
        "cannot read stylesheet and template",
    );
    theme("hyscribe-theme", "twentytwentyfive");
    refused("hyscribe-theme", &[], "is the active theme or its parent");
    theme("child", "hyscribe-theme");
    refused("hyscribe-theme", &[], "is the active theme or its parent");
    theme("twentytwentyfive", "twentytwentyfive");
    let done = delete("hyscribe-theme", &[]);
    assert_eq!((done.code, done.err.as_str()), (0, ""));
    assert_eq!(
        done.out,
        "Deleted themes/hyscribe-theme/ and 1 kept package(s).\n"
    );
    assert!(!folder.exists());
    assert!(
        !home
            .join("packages/themes/hyscribe-theme-0.1.0.hyx")
            .exists()
    );
    assert_eq!(std::fs::read(&plugin_package).unwrap(), b"theirs");
    // What an interrupted install left, with no folder, is not a deleted folder.
    let leftover = home.join("themes/.hyscribe-theme.new");
    std::fs::create_dir_all(&leftover).unwrap();
    let done = delete("hyscribe-theme", &[]);
    assert_eq!(
        (done.code, done.out.as_str()),
        (
            0,
            "There was no themes/hyscribe-theme/; removed 0 kept package(s).\n"
        ),
        "{}",
        done.err
    );
    assert!(!leftover.exists());
}

/// A renamed port, its id not the folder of the plugin file it stands in
/// for, is active while `active_plugins` names that file: `plugin delete`
/// neither runs its `uninstall` nor removes it, nor after an update to
/// another file while the one approved is still active.
#[test]
fn plugin_delete_knows_a_renamed_port_active() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let active = |value: &str| {
        let value = value.replace('\'', "''");
        saves_with(&[format!(
            "UPDATE wp_options SET option_value = '{value}' WHERE option_name = 'active_plugins'"
        )]);
    };
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_str!("../../hyscribe-ext/guest/hyscribe.ext.toml")
        .replace("id = \"hyscribe-test\"", "id = \"renamed\"")
        .replace(
            "\"hyscribe-test/hyscribe-test.php\"",
            "\"contact-form-7/wp-contact-form-7.php\"",
        );
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.join("renamed-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let installed = run_with(&["plugin", "install", "--unsigned", path], &[], home);
    assert_eq!(installed.code, 0, "{}", installed.err);
    let told = "into plugins/renamed/, standing in for contact-form-7/wp-contact-form-7.php";
    assert!(installed.out.contains(told), "{}", installed.out);
    let delete = || {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.insert("MODE".into(), "primary".into());
        let args = ["plugin", "delete", "renamed", "--keep-data"];
        run_as(&args, env, home, USER, child_server())
    };
    let folder = home.join("plugins/renamed");
    active("a:1:{i:0;s:36:\"contact-form-7/wp-contact-form-7.php\";}");
    let refused = delete();
    assert_eq!(refused.code, 1);
    let why = "renamed is active: deactivate it";
    assert!(refused.err.contains(why), "{}", refused.err);
    assert!(folder.is_dir());
    // An update to another file leaves the decided one active, which the
    // Plugins screen no longer finds: still refused, its uninstall not run.
    let found = hyscribe_ext::installed::list(&home.join("plugins")).remove(0);
    approve_every(&found);
    let decided = folder.join(hyscribe_ext::decisions::FILE);
    let moved = manifest.replace(
        "\"contact-form-7/wp-contact-form-7.php\"",
        "\"akismet/akismet.php\"",
    );
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", moved.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ]);
    std::fs::write(&file, package).unwrap();
    let updated = run_with(&["plugin", "install", "--unsigned", path], &[], home);
    assert_eq!(updated.code, 0, "{}", updated.err);
    assert!(decided.is_file());
    let refused = delete();
    assert!(refused.err.contains(why), "{}", refused.err);
    assert!(folder.is_dir());
    active("a:1:{i:0;s:11:\"other/x.php\";}");
    let done = delete();
    assert_eq!((done.code, done.err.as_str()), (0, ""));
    assert!(!folder.exists());
    active("a:0:{}");
}

/// `plugin delete` runs an extension's `uninstall` first (SDK 0.7, ADR
/// 0025), which drops its own table; `--keep-data` skips it, and an
/// uninstall that cannot run or fails deletes nothing.
#[test]
fn plugin_delete_uninstalls_first() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap().to_string();
    let install = || {
        let output = run_with(&["plugin", "install", "--unsigned", &path], &[], home);
        assert_eq!(output.code, 0);
        let approved = ["plugin", "grants", "hyscribe-test", "--approve-all"];
        assert_eq!(run_with(&approved, &[], home).code, 0);
    };
    let delete = |args: &[&str], extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.insert("MODE".into(), "primary".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let args = [&["plugin", "delete", "hyscribe-test"], args].concat();
        run_as(&args, env, home, USER, child_server())
    };
    let hooks = |value: &str| {
        saves_with(&[
            "DROP TABLE IF EXISTS wp_ext_log".to_string(),
            "CREATE TABLE wp_ext_log (id int)".to_string(),
            format!(
                "INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', '{value}')"
            ),
        ]);
    };
    let tables = || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let db = hyscribe_config::Database {
                name: "wordpress_saves".into(),
                ..hyscribe_testkit::fixture_database()
            };
            let pool = sqlx::MySqlPool::connect_lazy_with(
                sqlx::mysql::MySqlConnectOptions::new()
                    .host(&db.host)
                    .port(db.port)
                    .database(&db.name)
                    .username(&db.user)
                    .password(db.password.expose()),
            );
            let named = "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'wp_ext_log'";
            sqlx::query_scalar::<_, i64>(named).fetch_one(&pool).await.unwrap()
        })
    };
    let folder = home.join("plugins/hyscribe-test");
    install();
    hooks("refuse");
    let refused = delete(&[], &[]);
    assert_eq!(refused.code, 1);
    assert!(
        refused
            .err
            .contains("cannot run hyscribe-test's uninstall: its uninstall failed"),
        "{}",
        refused.err
    );
    assert!(refused.err.contains("--keep-data"), "{}", refused.err);
    assert!(folder.is_dir());
    hooks("invalid");
    let invalid = delete(&[], &[]);
    assert!(
        invalid
            .err
            .contains("dbDelta takes CREATE TABLE statements only"),
        "{}",
        invalid.err
    );
    saves_with(&[
        "UPDATE wp_options SET option_value = '1' WHERE option_name = 'db_version'".into(),
    ]);
    let unbegun = delete(&[], &[]);
    assert!(
        unbegun.err.contains("is not one this release writes to"),
        "{}",
        unbegun.err
    );
    let shadow = delete(&[], &[("MODE", "shadow")]);
    assert!(
        shadow.err.contains("shadow mode writes nothing"),
        "{}",
        shadow.err
    );
    hooks("table");
    // The reads' user reads `active_plugins`; the main user does not connect.
    let read_user = [
        ("DB_READ_USER", "wordpress"),
        ("DB_READ_PASSWORD", "reference-only"),
    ];
    let unopened = delete(&[], &[read_user[0], read_user[1], ("DB_PASSWORD", "wrong")]);
    assert!(
        unopened
            .err
            .contains("cannot run hyscribe-test's uninstall: "),
        "{}",
        unopened.err
    );
    assert!(folder.is_dir());
    std::fs::write(folder.join("extension.wasm"), b"not wasm").unwrap();
    let unloaded = delete(&[], &[]);
    assert!(
        unloaded.err.contains("it does not load"),
        "{}",
        unloaded.err
    );
    assert_eq!(tables(), 1);
    let kept = delete(&["--keep-data"], &[]);
    assert_eq!((kept.code, kept.err.as_str()), (0, ""));
    assert_eq!(tables(), 1);
    install();
    // A role it added goes with it.
    saves_with(&[
        "DROP TABLE IF EXISTS wp_ext_log".to_string(),
        "CREATE TABLE wp_ext_log (id int)".to_string(),
        "INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'table')".into(),
        r#"UPDATE wp_options SET option_value = REPLACE(option_value, 'a:5:{s:13:"administrator"', 'a:6:{s:11:"ext_manager";a:2:{s:4:"name";s:3:"Ext";s:12:"capabilities";a:0:{}}s:13:"administrator"') WHERE option_name = 'wp_user_roles'"#.into(),
    ]);
    let roles = || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let db = hyscribe_config::Database {
                name: "wordpress_saves".into(),
                ..hyscribe_testkit::fixture_database()
            };
            let db = hyscribe_db::Db::connect(&db).await.unwrap();
            String::from_utf8(db.option("wp_user_roles").await.unwrap().unwrap()).unwrap()
        })
    };
    assert!(roles().contains("ext_manager"));
    // A role that cannot be removed fails the delete after the uninstall
    // ran: the plugin and the role stay. The trigger is dropped whatever
    // the outcome.
    let sql = |statements: &[&str]| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use sqlx::Connection as _;
            let db = hyscribe_testkit::fixture_database();
            let options = sqlx::mysql::MySqlConnectOptions::new()
                .host(&db.host)
                .port(db.port)
                .database("wordpress_saves")
                .username(&db.user)
                .password(db.password.expose());
            let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
            for statement in statements {
                let ran = sqlx::raw_sql(sqlx::AssertSqlSafe((*statement).to_string()))
                    .execute(&mut conn)
                    .await;
                ran.unwrap();
            }
        });
    };
    struct Untrigger<'a>(&'a dyn Fn(&[&str]));
    impl Drop for Untrigger<'_> {
        fn drop(&mut self) {
            (self.0)(&["DROP TRIGGER IF EXISTS no_role_updates"]);
        }
    }
    sql(&[
        "DROP TRIGGER IF EXISTS no_role_updates",
        "UPDATE wp_options SET option_value = 'none' WHERE option_name = 'ext_hooks'",
        "CREATE TRIGGER no_role_updates BEFORE UPDATE ON wp_options FOR EACH ROW BEGIN IF NEW.option_name = 'wp_user_roles' THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'no'; END IF; END",
    ]);
    let untrigger = Untrigger(&sql);
    let stuck = delete(&[], &[]);
    assert_eq!(stuck.code, 1, "{}", stuck.err);
    assert!(
        stuck.err.contains("cannot run hyscribe-test's uninstall: ") && stuck.err.contains("no"),
        "{}",
        stuck.err
    );
    assert!(folder.is_dir() && roles().contains("ext_manager"));
    drop(untrigger);
    sql(&["UPDATE wp_options SET option_value = 'table' WHERE option_name = 'ext_hooks'"]);
    let done = delete(&[], &[]);
    assert_eq!((done.code, done.err.as_str()), (0, ""));
    assert!(!folder.exists());
    assert_eq!(tables(), 0);
    assert!(!roles().contains("ext_manager") && roles().starts_with("a:5:"));
}

/// `plugin install <name>` and `plugin update` need `EXTENSION_REGISTRY`,
/// whose host must pass the outbound client's checks (ADR 0024).
#[test]
fn plugin_install_by_name_needs_a_registry() {
    let home = tempfile::tempdir().unwrap();
    let off = [
        ("DB_NAME", "x"),
        ("DB_USER", "x"),
        ("EXTENSION_REGISTRY", "off"),
    ];
    let unset = run_with(&["plugin", "install", "hyscribe-test"], &off, home.path());
    assert_eq!(
        (unset.code, unset.err.as_str()),
        (
            1,
            "error: EXTENSION_REGISTRY is off: remove it to use the project's registry, or set it to a registry's https: URL\n"
        )
    );
    let local = [
        ("DB_NAME", "x"),
        ("DB_USER", "x"),
        ("EXTENSION_REGISTRY", "https://127.0.0.1/"),
    ];
    for args in [
        &["plugin", "install", "hyscribe-test@0.1.0", "--downgrade"][..],
        &["plugin", "update", "--all", "--allow-new-grants"],
        &["plugin", "update", "--check"],
        &["plugin", "update", "a", "b"],
    ] {
        let refused = run_with(args, &local, home.path());
        let why = "error: https://127.0.0.1/ is not a public address\n";
        assert_eq!((refused.code, refused.err.as_str()), (1, why), "{args:?}");
    }
    let unset = run_with(&["plugin", "update", "--all"], &[], home.path());
    let why = "error: no configuration: run ./hyscribe setup\n";
    assert_eq!((unset.code, unset.err.as_str()), (1, why));
    let which = run_with(&["plugin", "update"], &local, home.path());
    assert_eq!(which.code, 2);
    let both = run_with(&["plugin", "update", "--check", "a"], &local, home.path());
    assert_eq!(both.code, 2);
}

/// Resolves every name to a public address and connects to the test
/// registry.
struct Local(std::net::SocketAddr);

impl hyscribe_fetch::Net for Local {
    fn resolve<'a>(
        &'a self,
        _: &'a str,
        port: u16,
    ) -> hyscribe_fetch::Boxed<'a, Vec<std::net::SocketAddr>> {
        let address = std::net::SocketAddr::new([93, 184, 215, 14].into(), port);
        Box::pin(async move { Ok(vec![address]) })
    }

    fn dial(&self, _: std::net::SocketAddr) -> hyscribe_fetch::Boxed<'_, tokio::net::TcpStream> {
        Box::pin(tokio::net::TcpStream::connect(self.0))
    }
}

/// A test registry listing no plugin, signed by the test roots this build
/// trusts, and a client reaching it for every host.
pub(crate) fn test_registry() -> (hyscribe_testkit::registry::Served, hyscribe_fetch::Client) {
    use hyscribe_testkit::minisign::{Key, key_list, sign_keys};

    let served = hyscribe_testkit::registry::Served::start().unwrap();
    let now = signed::now();
    let keys = [(&Key(10), r#""index""#, now - 100, now + 1000)];
    let list = key_list(1, now + 1000, &keys, &[]);
    for (n, signature) in sign_keys(&list, 1, now + 1000, &[&Key(1), &Key(3)])
        .into_iter()
        .enumerate()
    {
        served.put(&format!("v1/keys.json.{}.minisig", n + 1), signature);
    }
    served.put("v1/keys.json", list);
    let index = format!(
        r#"{{"serial":1,"expires":{},"extensions":[],"revoked":[]}}"#,
        now + 1000
    );
    let comment = format!("hyscribe-index serial=1 expires={}", now + 1000);
    served.put(
        "v1/index.json.minisig",
        Key(10).sign(index.as_bytes(), &comment),
    );
    served.put("v1/index.json", index);
    let net = std::sync::Arc::new(Local(served.address));
    let roots = hyscribe_testkit::registry::roots();
    let client = hyscribe_fetch::Client::new(roots, net, std::sync::Arc::new(()));
    (served, client)
}

/// The registry commands over a test registry listing no plugin, signed
/// by the test roots this build trusts.
#[test]
fn registry_commands_reach_the_registry() {
    use hyscribe_registry::install::{Allow, Update};
    use registry::Asked;

    let _cache = lock_cache();
    let (served, client) = test_registry();
    let home = tempfile::tempdir().unwrap();
    let env = [
        ("DB_NAME", "x"),
        ("DB_USER", "x"),
        ("EXTENSION_REGISTRY", "https://pages.test/"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();
    let run = |asked| registry::command(home.path(), &env, &client, asked, Allow::default());
    let reply = |asked| run(asked).map(|reply| (reply.text, reply.code));
    let check = reply(Asked::Update(Update::Check)).unwrap();
    assert_eq!(
        check,
        ("No plugin installed from the registry.\n".into(), 0)
    );
    let all = reply(Asked::Update(Update::All)).unwrap();
    assert_eq!(all, ("No plugin installed from the registry.\n".into(), 0));
    let ids = ["a".to_string()];
    let missing = reply(Asked::Update(Update::Ids(&ids))).unwrap();
    assert_eq!(missing, ("error: a is not installed\n".into(), 1));
    for name in ["nothing", "nothing@1.0"] {
        let refused = reply(Asked::Install(name)).unwrap_err();
        assert_eq!(refused, "nothing is not a plugin in the registry");
    }
    for name in ["Bad", "bad@1 0", "@1"] {
        let refused = reply(Asked::Install(name)).unwrap_err();
        assert!(
            refused.starts_with(&format!("{name:?} is neither")),
            "{refused}"
        );
    }
    assert!(registry::is_file("a/b") && registry::is_file("a.hyx"));
    assert!(!registry::is_file("a"));
    served.remove("v1/keys.json");
    let gone = reply(Asked::Update(Update::Check)).unwrap_err();
    assert_eq!(
        gone,
        "https://pages.test/v1/keys.json is not there: https://pages.test/ is not a registry's base URL"
    );
    // Without EXTENSION_REGISTRY the project's registry is asked, here the
    // test server, whose certificate is for another name.
    let unset = [("DB_NAME", "x"), ("DB_USER", "x")]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
    let default = registry::command(
        home.path(),
        &unset,
        &client,
        Asked::Update(Update::Check),
        Allow::default(),
    );
    assert_eq!(
        default.err().unwrap(),
        "cannot fetch https://registry.hyscribe.org/v1/keys.json: the TLS connection failed"
    );
}

/// `update`'s and `install`'s flags reach the registry commands as given.
#[test]
fn registry_flags_are_read() {
    use hyscribe_registry::install::Update;
    let ids = ["a".to_string()];
    assert!(matches!(which(true, false, &ids), Update::Check));
    assert!(matches!(which(false, true, &ids), Update::All));
    assert!(matches!(which(false, false, &ids), Update::Ids([id]) if id == "a"));
    let args = [
        "hyscribe",
        "plugin",
        "install",
        "a",
        "--downgrade",
        "--allow-new-grants",
        "--replace-local",
    ];
    let Some(Command::Plugin {
        command:
            PluginCommand::Install {
                allow,
                replace_local,
                ..
            },
    }) = Cli::try_parse_from(args).unwrap().command
    else {
        panic!("not an install");
    };
    let read = allow.allow(replace_local);
    assert!(read.downgrade && read.new_grants && read.replace_local);
    let none = AllowArgs {
        downgrade: false,
        allow_new_grants: false,
    }
    .allow(false);
    assert!(!(none.downgrade || none.new_grants || none.replace_local));
}

/// The service serves visitors' pages through the page cache in cache/pages
/// with `PAGE_CACHE=on`, `cache flush` empties it while it runs, and a cache
/// folder that cannot be made stops the start (ADR 0027).
#[test]
fn the_page_cache_serves_and_flushes() {
    use std::os::unix::fs::MetadataExt;
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut env = site_env(home);
    env.insert("PAGE_CACHE".into(), "on".into());
    let run = |args: &[&str]| run_as(args, env.clone(), home, USER, child_server());
    let started = run(&["service", "start"]);
    assert_eq!(started.code, 0, "{}", started.err);
    let first = http_get(site_port(home), "/?p=1");
    let second = http_get(site_port(home), "/?p=1");
    assert!(first.starts_with("HTTP/1.1 200 OK"), "{first}");
    let without_date = |page: &str| {
        let lines = page.lines().filter(|line| !line.starts_with("date: "));
        lines.collect::<Vec<_>>().join("\n")
    };
    assert_eq!(without_date(&first), without_date(&second));
    let pages = home.join("cache/pages");
    let stored = || {
        let folders = std::fs::read_dir(&pages).into_iter().flatten().flatten();
        let hashed = folders.filter(|f| f.file_name().len() == 2);
        hashed
            .flat_map(|f| std::fs::read_dir(f.path()).into_iter().flatten())
            .count()
    };
    assert_eq!(stored(), 1);
    let before = std::fs::metadata(&pages).unwrap().ino();
    let flushed = run(&["cache", "flush"]);
    assert_eq!(flushed.code, 0, "{}", flushed.err);
    // The service may hear of the flush during a fill, which it then drops,
    // and purges once more a moment later, so the page is asked again until
    // a new folder holds it.
    let refilled = (0..50).any(|_| {
        let again = http_get(site_port(home), "/?p=1");
        assert_eq!(without_date(&first), without_date(&again));
        let after = std::fs::metadata(&pages).map(|m| m.ino());
        std::thread::sleep(std::time::Duration::from_millis(100));
        after.is_ok_and(|after| after != before) && stored() == 1
    });
    assert!(refilled, "purged and filled again");
    let stopped = run(&["service", "stop"]);
    assert_eq!(stopped.code, 0, "{}", stopped.err);
    std::fs::remove_dir_all(home.join("cache")).unwrap();
    std::fs::write(home.join("cache"), "").unwrap();
    let refused = run(&["start"]);
    assert!(
        refused
            .err
            .starts_with("error: cannot open the page cache in cache/pages: "),
        "{}",
        refused.err
    );
}

#[test]
fn server_env_leaves_out_the_allocator_options() {
    let env: HashMap<String, String> = [
        ("DB_HOST", "db"),
        ("MIMALLOC_VERBOSE", "1"),
        ("mimalloc_show_stats", "1"),
        ("MIMALLOC", "kept"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let mut kept = server_env(&env);
    kept.sort();
    let names: Vec<&str> = kept.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, ["DB_HOST", "MIMALLOC"]);
    assert_eq!(kept[0].1, "db");
}

/// `DB_EXTENSION_USERS` (ADR 0025): `off` makes no accounts; `auto` makes
/// them where the main account may, else logs that the checker alone
/// guards; `on` refuses to start where it may not, shadow mode included.
#[test]
fn db_extension_users_decides_the_accounts() {
    // The password check plugin is the server's, for every test's accounts.
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let made = async |pairs: &[(&str, &str)]| {
        let mut values: HashMap<String, String> = fixture_db()
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        values.extend(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let config = hyscribe_config::from_map(&values).unwrap();
        let writer = hyscribe_db::Writer::open(&config.database, config.mode).await;
        let writer = writer.unwrap();
        let mut out = Vec::new();
        let accounts = extension_accounts(&config, writer.as_ref(), &mut out).await;
        let accounts = accounts.map(|accounts| accounts.is_some());
        (accounts, String::from_utf8(out).unwrap())
    };
    let auto = ("DB_EXTENSION_USERS", "auto");
    let root = [
        ("DB_USER", "root"),
        ("DB_PASSWORD", "reference-only"),
        ("MODE", "primary"),
        auto,
    ];
    let guarded = "the checker alone guards extensions' statements\n";
    let may_not =
        "wordpress may not create users and grant SELECT, INSERT, UPDATE and DELETE on wordpress";
    runtime.block_on(async {
        let on = made(&root).await;
        assert_eq!(on, (Ok(true), "extension database accounts: on\n".into()));
        let off = made(&[root[0], root[1], root[2], ("DB_EXTENSION_USERS", "off")]).await;
        assert_eq!(off, (Ok(false), String::new()));
        // Without the key, the default, a main account that may makes none.
        let default = made(&root[..3]).await;
        assert_eq!(default, (Ok(false), String::new()));
        let fallback = made(&[("MODE", "primary"), auto]).await;
        let line = format!("extension database accounts: off, as {may_not}; {guarded}");
        assert_eq!(fallback, (Ok(false), line));
        let shadow = made(&[auto]).await;
        let line =
            format!("extension database accounts: off, as shadow mode makes none; {guarded}");
        assert_eq!(shadow, (Ok(false), line));
        let refused = made(&[("MODE", "primary"), ("DB_EXTENSION_USERS", "on")]).await;
        let why = format!("DB_EXTENSION_USERS is on, but {may_not}");
        assert_eq!(refused, (Err(why), String::new()));
        let refused = made(&[("DB_EXTENSION_USERS", "on")]).await;
        let why = "DB_EXTENSION_USERS is on, but shadow mode makes none".to_string();
        assert_eq!(refused, (Err(why), String::new()));
        // MariaDB's password check plugin refuses the hash accounts are made
        // with; MySQL has no such plugin to load, and makes them.
        let pool = sqlx::MySqlPool::connect_lazy_with(
            sqlx::mysql::MySqlConnectOptions::new()
                .host(&hyscribe_testkit::fixture_database().host)
                .port(hyscribe_testkit::fixture_database().port)
                .username("root")
                .password("reference-only"),
        );
        let version: String = sqlx::query_scalar("SELECT VERSION()")
            .fetch_one(&pool)
            .await
            .unwrap();
        let install = sqlx::raw_sql("INSTALL SONAME 'simple_password_check'");
        let _ = sqlx::Executor::execute(&pool, install).await;
        let checked = made(&root).await;
        let uninstall = sqlx::raw_sql("UNINSTALL SONAME 'simple_password_check'");
        let _ = sqlx::Executor::execute(&pool, uninstall).await;
        let plugin = checked.1.contains("MariaDB's password check plugin");
        assert_eq!(
            (checked.0, plugin),
            (
                Ok(!version.contains("MariaDB")),
                version.contains("MariaDB")
            ),
            "{}",
            checked.1
        );
    });
}

/// With `DB_EXTENSION_USERS` off, the start log names the accounts an
/// earlier `auto` left, as far as the main account can list them.
#[test]
fn off_names_the_accounts_left_behind() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let installed = run_with(
        &["plugin", "install", "--unsigned", file.to_str().unwrap()],
        &[],
        home,
    );
    assert_eq!(installed.code, 0);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let logged = async |pairs: &[(&str, &str)]| {
        let mut values: HashMap<String, String> = fixture_db()
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        values.extend(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let config = hyscribe_config::from_map(&values).unwrap();
        let writer = hyscribe_db::Writer::open(&config.database, config.mode).await;
        let mut out = Vec::new();
        left_accounts(&config, writer.unwrap().as_ref(), home, &mut out).await;
        String::from_utf8(out).unwrap()
    };
    let root = [
        ("DB_USER", "root"),
        ("DB_PASSWORD", "reference-only"),
        ("MODE", "primary"),
    ];
    runtime.block_on(async {
        assert_eq!(logged(&root).await, "");
        let database = hyscribe_config::Database {
            user: "root".into(),
            password: hyscribe_config::Secret::new("reference-only"),
            ..hyscribe_testkit::fixture_database()
        };
        let writer = hyscribe_db::Writer::open(&database, Mode::Primary).await;
        let accounts = writer.unwrap().unwrap().accounts(&database).await.unwrap();
        let posts = ["posts".to_string()];
        let read = hyscribe_db::Granted {
            own: &[],
            read: &posts,
            write: &[],
            personal: false,
        };
        accounts.grant("hyscribe-test", Ok("first-pw".into()), read).await.unwrap();
        let name = accounts.name("hyscribe-test");
        let how = "drop each with DROP USER, or `hyscribe plugin delete <id>` for its extension";
        let line = format!("extension database accounts: off, 1 made earlier remain ({name}); {how}\n");
        assert_eq!(logged(&root).await, line);
        let explicit = [root[0], root[1], root[2], ("DB_EXTENSION_USERS", "off")];
        assert_eq!(logged(&explicit).await, line);
        // Only `off` speaks of them, and shadow mode has no writer to ask.
        assert_eq!(logged(&[root[0], root[1], root[2], ("DB_EXTENSION_USERS", "auto")]).await, "");
        assert_eq!(logged(&[]).await, "");
        accounts.remove("hyscribe-test").await.unwrap();
        assert_eq!(logged(&root).await, "");
        // A main account that cannot read the server's users cannot count.
        let unknown = logged(&[("MODE", "primary")]).await;
        let line = format!(
            "extension database accounts: off, 1 installed extension(s) may have accounts made earlier, which wordpress cannot list; {how}\n"
        );
        assert_eq!(unknown, line);
    });
}

/// `plugin delete` drops the extension's database account where the main
/// account may (ADR 0025), with `--keep-data` too.
#[test]
fn plugin_delete_drops_the_account() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    saves_with(&["DELETE FROM wp_options WHERE option_name = 'active_plugins'".to_string()]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let manifest = include_bytes!("../../hyscribe-ext/guest/hyscribe.ext.toml");
    let package = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest, true),
        ("extension.wasm", guest::component(), true),
    ]);
    let file = home.join("hyscribe-test-0.1.0.hyx");
    std::fs::write(&file, package).unwrap();
    let path = file.to_str().unwrap();
    let installed = run_with(&["plugin", "install", "--unsigned", path], &[], home);
    assert_eq!(installed.code, 0);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        user: "root".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        ..hyscribe_testkit::fixture_database()
    };
    let posts = ["posts".to_string()];
    let name = runtime.block_on(async {
        let writer = hyscribe_db::Writer::open(&root, Mode::Primary).await;
        let accounts = writer.unwrap().unwrap().accounts(&root).await.unwrap();
        let read = hyscribe_db::Granted {
            own: &[],
            read: &posts,
            write: &[],
            personal: false,
        };
        let granted = accounts.grant("hyscribe-test", Ok("first-pw".into()), read);
        granted.await.unwrap();
        accounts.name("hyscribe-test")
    });
    let logs_in = || {
        let account = hyscribe_config::Database {
            user: name.clone(),
            password: hyscribe_config::Secret::new("first-pw-aA1"),
            ..root.clone()
        };
        runtime.block_on(hyscribe_db::Db::connect(&account)).is_ok()
    };
    assert!(logs_in());
    let mut env = site_env(home);
    let pairs = [
        ("DB_NAME", "wordpress_saves"),
        ("DB_USER", "root"),
        ("DB_PASSWORD", "reference-only"),
        ("MODE", "primary"),
    ];
    env.extend(pairs.map(|(k, v)| (k.to_string(), v.to_string())));
    let args = ["plugin", "delete", "hyscribe-test", "--keep-data"];
    let delete = |extra: &[(&str, &str)]| {
        let mut env = env.clone();
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&args, env, home, USER, child_server())
    };
    // The reads' user reads `active_plugins`; the main user does not connect.
    let unopened = delete(&[
        ("DB_READ_USER", "wordpress"),
        ("DB_READ_PASSWORD", "reference-only"),
        ("DB_PASSWORD", "wrong"),
    ]);
    assert!(
        unopened.err.contains("cannot open the writer: "),
        "{}",
        unopened.err
    );
    let refused = delete(&[("DB_USER", "wordpress"), ("DB_EXTENSION_USERS", "on")]);
    assert!(
        refused.err.contains("DB_EXTENSION_USERS is on, but"),
        "{}",
        refused.err
    );
    assert!(logs_in());
    let deleted = delete(&[]);
    assert_eq!((deleted.code, deleted.err.as_str()), (0, ""));
    assert!(!logs_in());
    // An update that changes the grants leaves the extension to approve
    // again and drops its account; one that keeps them leaves both.
    let install = |version: &str, read: &str| {
        let text = String::from_utf8(manifest.to_vec()).unwrap();
        let text = text.replace("version = \"0.1.0\"", &format!("version = \"{version}\""));
        let grant = "read = [\"posts\", \"comments\", \"options\", \"usermeta\", \"users\"]";
        let text = text.replace(grant, read);
        let package = hyscribe_testkit::hyx::zip(&[
            ("hyscribe.ext.toml", text.as_bytes(), true),
            ("extension.wasm", guest::component(), true),
        ]);
        let file = home.join(format!("hyscribe-test-{version}.hyx"));
        std::fs::write(&file, package).unwrap();
        let args = ["plugin", "install", "--unsigned", file.to_str().unwrap()];
        let output = run_as(&args, env.clone(), home, USER, child_server());
        assert_eq!((output.code, output.err.as_str()), (0, ""), "{version}");
    };
    let same = "read = [\"posts\", \"comments\", \"options\", \"usermeta\", \"users\"]";
    install("0.1.1", same);
    let found = hyscribe_ext::installed::list(&home.join("plugins")).remove(0);
    approve_every(&found);
    runtime.block_on(async {
        let writer = hyscribe_db::Writer::open(&root, Mode::Primary).await;
        let accounts = writer.unwrap().unwrap().accounts(&root).await.unwrap();
        let read = hyscribe_db::Granted {
            own: &[],
            read: &posts,
            write: &[],
            personal: false,
        };
        let granted = accounts.grant("hyscribe-test", Ok("first-pw".into()), read);
        granted.await.unwrap();
    });
    install("0.1.2", same);
    assert!(logs_in());
    install("0.1.3", "read = [\"posts\"]");
    assert!(!logs_in());
}

mod cache;
mod stack;

/// Browser installs read the trusted keys and the registry only with the
/// switch on, and a key that does not read stops the start.
#[test]
fn browser_installs_follow_the_switch() {
    use hyscribe_testkit::minisign::Key;

    let home = Path::new("/srv/hyscribe");
    let config = |switch: &str, keys: &str| {
        let values = [
            ("DB_NAME", "x"),
            ("DB_USER", "x"),
            ("EXTENSION_BROWSER_INSTALL", switch),
            ("EXTENSION_TRUSTED_KEYS", keys),
            ("EXTENSION_REGISTRY", "https://pages.test/"),
        ];
        let values = values.map(|(k, v)| (k.to_string(), v.to_string()));
        hyscribe_config::from_map(&values.into()).unwrap()
    };
    assert!(
        browser_install(&config("off", "RWQx"), home)
            .unwrap()
            .is_none()
    );
    let on = browser_install(&config("on", &Key(7).public()), home)
        .unwrap()
        .unwrap();
    assert_eq!(on.home, home);
    assert_eq!(
        on.trusted.iter().map(|key| key.id()).collect::<Vec<_>>(),
        [Key(7).id()]
    );
    assert_eq!(on.registry.as_deref(), Some("https://pages.test/"));
    assert!(browser_install(&config("on", "RWQx"), home).is_err());
}

/// `hyscribe upgrade` upgrades a 7.1.3 install once, in primary mode only.
#[test]
fn upgrade_brings_the_database_to_7_2() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let load = |version: &str| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let db = hyscribe_config::Database {
            name: "wordpress_saves".into(),
            ..hyscribe_testkit::fixture_database()
        };
        runtime
            .block_on(hyscribe_testkit::writes::load_install(&db, version))
            .unwrap();
    };
    load("7.1.3");
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let upgrade = |extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        run_as(&["upgrade"], env, home, USER, child_server())
    };
    let shadow = upgrade(&[]);
    assert_eq!(
        shadow.err,
        "error: shadow mode writes nothing: set MODE=primary to upgrade\n"
    );
    assert_eq!(shadow.code, 1);
    let primary = [("MODE", "primary")];
    let done = upgrade(&primary);
    assert_eq!(done.code, 0, "{}", done.err);
    assert!(
        done.out
            .starts_with("Upgraded the database from db_version 61833 to 64486.\n"),
        "{}",
        done.out
    );
    assert_eq!(
        upgrade(&primary).out,
        "The database is already at db_version 64486: nothing to upgrade.\n"
    );
    let unreachable = upgrade(&[("MODE", "primary"), ("DB_PORT", "1")]);
    assert!(
        unreachable
            .err
            .starts_with("error: cannot open the writer: "),
        "{}",
        unreachable.err
    );
    // An upgrade whose statement fails changes nothing.
    load("7.1.3");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let trigger = "CREATE TRIGGER hs_refuse BEFORE INSERT ON wp_options FOR EACH ROW \
                   SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'";
    runtime
        .block_on(hyscribe_testkit::writes::run_sql(&db, trigger.into()))
        .unwrap();
    let failed = upgrade(&primary);
    assert_eq!(failed.code, 1);
    assert!(
        failed
            .err
            .starts_with("error: the upgrade failed and changed nothing: "),
        "{}",
        failed.err
    );
    // A database at a version this release does not write to is refused.
    saves_with(&[
        "UPDATE wp_options SET option_value = '1' WHERE option_name = 'db_version'".into(),
    ]);
    let refused = upgrade(&primary);
    assert!(
        refused.err.starts_with("error: cannot upgrade: "),
        "{}",
        refused.err
    );
    let root = run_as(&["upgrade"], site_env(home), home, 0, child_server());
    assert!(root.err.starts_with("error: refusing to run as root"));
    load("7.1.3-upgraded-7.2");
}

/// `hyscribe search-replace` over a site that holds its old address in
/// plain, serialized and JSON values, in more rows than one transaction
/// takes: a dry run writes nothing, `--apply` rewrites with the right
/// lengths and leaves `guid` and what does not decode alone.
#[test]
fn search_replace_moves_the_addresses_of_a_site() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let digits = "(SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 \
                  UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL \
                  SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9)";
    let bulk = format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         SELECT 1, 'hs_bulk', CONCAT('http://old.test/', a.d + 10 * b.d + 100 * c.d + 1000 * e.d) \
         FROM {digits} a, {digits} b, {digits} c, {digits} e \
         WHERE a.d + 10 * b.d + 100 * c.d + 1000 * e.d < 1203"
    );
    let bad = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
        SELECT 1, 'hs_bad', 'a:1:{s:1:\"a\";s:20:\"http://old.test/xyz\";}' FROM \
        (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL \
         SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL \
         SELECT 8 UNION ALL SELECT 9 UNION ALL SELECT 10 UNION ALL SELECT 11) twelve";
    let meta = r#"INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
        (1, 'hs_plain', 'Visit http://old.test/a and http://old.test/b'),
        (1, 'hs_ser', 'a:1:{s:1:"u";s:19:"http://old.test/abc";}'),
        (1, 'hs_json', '{"u":"http:\\/\\/old.test\\/a"}'),
        (1, 'hs_upper', 'HTTP://OLD.TEST/x')"#;
    saves_with(&[
        meta.into(),
        bulk,
        bad.into(),
        "UPDATE wp_posts SET post_content = 'Go <a href=\"http://old.test/p\">here</a>', \
         guid = 'http://old.test/?p=1' WHERE ID = 1"
            .into(),
        "UPDATE wp_options SET option_value = 'http://old.test' \
         WHERE option_name IN ('home', 'siteurl')"
            .into(),
        r#"INSERT INTO wp_options (option_name, option_value, autoload) VALUES
        ('hs_ser_opt', 'a:1:{s:1:"h";s:15:"http://old.test";}', 'no')"#
            .into(),
    ]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let search = |args: &[&str], extra: &[(&str, &str)]| {
        let mut env = site_env(home);
        env.insert("DB_NAME".into(), "wordpress_saves".into());
        env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let args: Vec<&str> = ["search-replace"]
            .into_iter()
            .chain(args.iter().copied())
            .collect();
        run_as(&args, env, home, USER, child_server())
    };
    let primary = [("MODE", "primary")];
    let old = "http://old.test";
    let new = "https://new.test";
    let value = |key: &str| {
        let sql = format!("SELECT meta_value FROM wp_postmeta WHERE meta_key = '{key}'");
        saves_scalar(&sql).unwrap()
    };
    let count = |sql: &str| saves_scalar(sql).unwrap();

    let shadow = search(&[old, new, "--apply"], &[]);
    assert_eq!(
        shadow.err,
        "error: shadow mode writes nothing: set MODE=primary to search and replace\n"
    );
    assert_eq!(shadow.code, 1);

    let dry = search(&[old, new], &primary);
    assert_eq!(dry.code, 0, "{}", dry.err);
    assert!(
        dry.out
            .contains("wp_postmeta.meta_value: 1206 rows, 1207 replacements\n"),
        "{}",
        dry.out
    );
    assert!(
        dry.out
            .contains("wp_posts.post_content: 1 rows, 1 replacements\n")
    );
    assert!(
        dry.out
            .contains("wp_options.option_value: 3 rows, 3 replacements\n")
    );
    assert!(!dry.out.contains("guid"));
    assert!(
        dry.out
            .contains("  12 values hold the address where it cannot be rewritten safely")
    );
    assert!(dry.out.contains(" and 2 more\n"), "{}", dry.out);
    assert!(
        dry.out
            .contains("Total: 1210 rows, 1211 replacements, 12 values left as they are.\n")
    );
    assert!(
        dry.out
            .ends_with("Run again with --apply to write these changes.\n")
    );
    assert_eq!(
        value("hs_ser"),
        "a:1:{s:1:\"u\";s:19:\"http://old.test/abc\";}"
    );
    assert_eq!(
        count("SELECT option_value FROM wp_options WHERE option_name = 'home'"),
        old
    );

    let only = search(
        &[old, new, "--skip-columns", "meta_value,post_content"],
        &primary,
    );
    assert!(
        only.out
            .contains("Total: 3 rows, 3 replacements, 0 values left as they are.\n"),
        "{}",
        only.out
    );
    let option = search(&[old, new, "--tables", "wp_options,users"], &primary);
    assert!(
        option
            .out
            .contains("Total: 3 rows, 3 replacements, 0 values"),
        "{}",
        option.out
    );

    let applied = search(&[old, new, "--apply"], &primary);
    assert_eq!(applied.code, 0, "{}", applied.err);
    assert!(
        applied
            .out
            .contains("Total: 1210 rows, 1211 replacements, 12 values left as they are.\n")
    );
    assert!(
        applied
            .out
            .ends_with("Written. The service's object cache is emptied on its next read.\n")
    );
    assert_eq!(
        value("hs_plain"),
        "Visit https://new.test/a and https://new.test/b"
    );
    assert_eq!(
        value("hs_ser"),
        "a:1:{s:1:\"u\";s:20:\"https://new.test/abc\";}"
    );
    assert_eq!(value("hs_json"), "{\"u\":\"https:\\/\\/new.test\\/a\"}");
    assert_eq!(value("hs_upper"), "HTTP://OLD.TEST/x");
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM wp_postmeta WHERE meta_key = 'hs_bulk' \
               AND meta_value LIKE 'https://new.test/%'"
        ),
        "1203"
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM wp_postmeta WHERE meta_key = 'hs_bad' \
               AND meta_value LIKE '%http://old.test/xyz%'"
        ),
        "12"
    );
    assert_eq!(
        count("SELECT option_value FROM wp_options WHERE option_name = 'siteurl'"),
        new
    );
    assert_eq!(
        count("SELECT option_value FROM wp_options WHERE option_name = 'hs_ser_opt'"),
        "a:1:{s:1:\"h\";s:16:\"https://new.test\";}"
    );
    assert_eq!(
        count("SELECT guid FROM wp_posts WHERE ID = 1"),
        "http://old.test/?p=1"
    );

    let guid = search(
        &[old, new, "--apply", "--include-guid", "--tables", "posts"],
        &primary,
    );
    assert!(
        guid.out.contains("wp_posts.guid: 1 rows, 1 replacements\n"),
        "{}",
        guid.out
    );
    assert_eq!(
        count("SELECT guid FROM wp_posts WHERE ID = 1"),
        "https://new.test/?p=1"
    );
    let skipped_guid = search(
        &[old, new, "--include-guid", "--skip-columns", "guid"],
        &primary,
    );
    assert!(!skipped_guid.out.contains("guid"));

    for (args, message) in [
        (
            vec![old, old],
            "error: the old and the new text must differ",
        ),
        (vec!["", new], "error: the old and the new text must differ"),
        (
            vec![old, new, "--tables", "wp_nope"],
            "error: wp_nope is not a table of this site",
        ),
        (
            vec![old, new, "--skip-columns", "nope"],
            "error: nope is not a column that is searched: post_content, ",
        ),
    ] {
        let refused = search(&args, &primary);
        assert_eq!(refused.code, 1);
        assert!(refused.err.starts_with(message), "{}", refused.err);
    }
    // A plugin's table is searched only where it is named, by its text
    // columns, and in the same run as the core tables named with it.
    saves_with(&[
        "DROP TABLE IF EXISTS wp_hs_forms, wp_hs_pairs".into(),
        "CREATE TABLE wp_hs_forms (id BIGINT UNSIGNED NOT NULL PRIMARY KEY, \
         settings LONGTEXT, link VARCHAR(18), code CHAR(30))"
            .into(),
        r#"INSERT INTO wp_hs_forms VALUES
        (1, 'a:1:{s:1:"u";s:17:"http://old.test/f";}', 'http://old.test', 'http://old.test'),
        (2, 'See http://old.test', 'http://old.test/ab', NULL)"#
            .into(),
        "CREATE TABLE wp_hs_pairs (a INT, b INT, c TEXT, PRIMARY KEY (a, b))".into(),
    ]);
    let unnamed = search(&[old, new], &primary);
    assert!(!unnamed.out.contains("wp_hs_forms"), "{}", unnamed.out);
    let named = ["--tables", "wp_hs_forms,hs_forms,links"];
    let dry = search(&[&[old, new][..], &named].concat(), &primary);
    assert!(
        dry.out.contains(
            "wp_hs_forms.settings: 2 rows, 2 replacements\n\
             wp_hs_forms.link: 1 rows, 1 replacements\n  1 values hold"
        ) && dry
            .out
            .contains("Total: 3 rows, 3 replacements, 1 values left"),
        "{}{}",
        dry.out,
        dry.err
    );
    let settings = |id: u64| count(&format!("SELECT settings FROM wp_hs_forms WHERE id = {id}"));
    assert_eq!(settings(2), "See http://old.test");
    let skip = ["--skip-columns", "link", "--apply"];
    let applied = search(&[&[old, new][..], &named, &skip].concat(), &primary);
    assert!(
        applied
            .out
            .contains("Total: 2 rows, 2 replacements, 0 values"),
        "{}{}",
        applied.out,
        applied.err
    );
    assert_eq!(settings(1), r#"a:1:{s:1:"u";s:18:"https://new.test/f";}"#);
    assert_eq!(settings(2), "See https://new.test");
    let kept = "SELECT CONCAT(link, ' ', code) FROM wp_hs_forms WHERE id = 1";
    assert_eq!(count(kept), "http://old.test http://old.test");
    let refused = search(&[old, new, "--tables", "wp_hs_pairs"], &primary);
    assert!(
        refused
            .err
            .starts_with("error: wp_hs_pairs has no primary key of one integer column"),
        "{}",
        refused.err
    );
    let skipped = search(
        &[
            old,
            new,
            "--tables",
            "wp_hs_forms",
            "--skip-columns",
            "nope",
        ],
        &primary,
    );
    assert_eq!(skipped.code, 1);
    let err = &skipped.err;
    assert_eq!(err.matches("meta_value").count(), 1, "{err}");
    assert!(err.contains("settings"), "{err}");
    saves_with(&["DROP TABLE wp_hs_forms, wp_hs_pairs".into()]);
    let unreachable = search(&[old, new], &[("MODE", "primary"), ("DB_PORT", "1")]);
    assert!(
        unreachable
            .err
            .starts_with("error: cannot open the writer: "),
        "{}",
        unreachable.err
    );
    // An address that would not fit its column is left whole, not cut short.
    saves_with(&["UPDATE wp_users SET user_url = 'http://old.test/me' WHERE ID = 1".into()]);
    let long = format!("https://{}.test", "n".repeat(90));
    let cut = search(&[old, &long, "--apply", "--tables", "users"], &primary);
    assert!(
        cut.out
            .contains("wp_users.user_url: 0 rows, 0 replacements\n  1 values"),
        "{}{}",
        cut.out,
        cut.err
    );
    assert_eq!(
        saves_scalar("SELECT user_url FROM wp_users WHERE ID = 1").unwrap(),
        "http://old.test/me"
    );
    saves_with(&[meta.into()]);
    // A statement that fails stops the run with the column's name.
    let trigger = "CREATE TRIGGER hs_refuse_meta BEFORE UPDATE ON wp_postmeta FOR EACH ROW \
                   SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'";
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(hyscribe_testkit::writes::run_sql(&db, trigger.into()))
        .unwrap();
    let failed = search(
        &[old, "http://again.test", "--apply", "--tables", "postmeta"],
        &primary,
    );
    assert!(
        failed.err.starts_with("error: meta_value: ")
            && failed.err.contains("The run stopped part way"),
        "{}",
        failed.err
    );
    saves_with(&["DROP TABLE wp_links".into()]);
    let unread = search(&[old, new, "--tables", "links"], &primary);
    assert!(
        unread.err.starts_with("error: link_url: ") && unread.err.contains("wp_links"),
        "{}",
        unread.err
    );
    saves_with(&[
        "UPDATE wp_options SET option_value = '1' WHERE option_name = 'db_version'".into(),
    ]);
    let refused = search(&[old, new], &primary);
    assert!(
        refused.err.starts_with("error: post_content: ")
            && !refused.err.contains("stopped part way"),
        "{}",
        refused.err
    );
    let refused = search(&[old, new, "--tables", "wp_hs_forms"], &primary);
    assert_eq!(refused.code, 1);
    assert!(refused.err.contains("db_version"), "{}", refused.err);
    let root = run_as(
        &["search-replace", old, new],
        site_env(home),
        home,
        0,
        child_server(),
    );
    assert!(root.err.starts_with("error: refusing to run as root"));
    saves_with(&[]);
}

#[test]
fn the_probe_is_named_by_the_clock() {
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let named = signed::now();
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!((before..=after).contains(&named));
}
