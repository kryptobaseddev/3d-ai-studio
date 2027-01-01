//! The app: the part behind the web server, and the web server (web/, TanStack Start) beside it, until either stops.
//!
//! It listens on this computer only and answers only calls that carry a secret made at each start. The web server is the one door: it signs
//! people in and passes their id on.

use crate::{
    App, Desk, Heads, MAX_BODY, NOBODY, Parts, Reply, Request, agents, answer, failed, features, local, log, percent,
};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, Request as Asked, StatusCode, header},
    response::Response,
};
use http_body::Frame;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs, io,
    net::{Ipv4Addr, UdpSocket},
    path::Path,
    pin::Pin,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    task::{Context, Poll},
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{Ctx, Fail, Res, journal};
use tokio::{runtime::Runtime, sync::mpsc};
use tokio_util::io::ReaderStream;
use ureq::tls::TlsConfig;

/// Another program on this computer, by its name.
pub fn program(name: &str) -> Option<std::path::PathBuf> {
    studio3d_models::place::program(&[name])
}

/// Where the web server is reached. Known here once it is chosen; before that only the environment knows.
struct Web {
    host: String,
    port: u16,
    tls: bool,
}

static WEB: OnceLock<Web> = OnceLock::new();

/// A word of the environment. What this start chose comes first.
pub fn set(k: &str) -> Option<String> {
    let ours = WEB.get().and_then(|w| match k {
        "APP_HOST" => Some(w.host.clone()),
        "APP_PORT" => Some(w.port.to_string()),
        _ => None,
    });
    ours.or_else(|| env::var(k).ok()).filter(|v| !v.is_empty())
}

pub fn in_container() -> bool {
    Path::new("/.dockerenv").exists()
}

/// This computer's address at home.
pub fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect(("192.0.2.1", 9)).ok()?; // picks a route; sends nothing
    Some(s.local_addr().ok()?.ip().to_string())
}

/// Whether an app runs at this address of ours.
pub fn is_up(port: u16) -> bool {
    let said = here(Duration::from_secs(2))
        .get(format!("http://localhost:{port}/health"))
        .call();
    said.is_ok_and(|r| r.status().is_success())
}

/// Asks the web server something in our own name. Nothing: it can't be reached.
pub fn ask_web(app: &App, path: &str, d: &Value) -> Option<(u16, Value)> {
    let tls = WEB.get().map_or_else(|| set("APP_TLS_CERT").is_some(), |w| w.tls);
    let host = set("APP_HOST").unwrap_or("127.0.0.1".into());
    let host = match host.as_str() {
        "0.0.0.0" | "::" | "localhost" => "127.0.0.1".into(),
        h if h.contains(':') => format!("[{h}]"),
        _ => host,
    };
    let port = set("APP_PORT").unwrap_or("8765".into());
    let url = format!("{}://{host}:{port}{path}", if tls { "https" } else { "http" });
    let mut r = here(Duration::from_secs(30))
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-Engine-Secret", &app.secret)
        .send(d.to_string())
        .ok()?;
    let status = r.status().as_u16();
    let said = r.body_mut().read_to_vec().ok()?;
    Some((status, serde_json::from_slice(&said).unwrap_or_default()))
}

/// For our own server on this computer, whose certificate names another address.
fn here(time: Duration) -> ureq::Agent {
    let tls = TlsConfig::builder().disable_verification(true).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .proxy(None)
        .http_status_as_error(false)
        .timeout_global(Some(time))
        .build()
        .into()
}

// ---- answers

const JSON: HeaderValue = HeaderValue::from_static("application/json");
const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

fn said(status: u16, v: &Value) -> Response {
    let mut r = Response::new(Body::from(v.to_string()));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    r.headers_mut().insert(header::CONTENT_TYPE, JSON);
    r.headers_mut().insert(header::CACHE_CONTROL, NO_STORE);
    r
}

fn wrong(status: u16, why: &str) -> Response {
    said(status, &json!({"error": why}))
}

fn with(mut r: Response, name: HeaderName, value: &'static str) -> Response {
    r.headers_mut().insert(name, HeaderValue::from_static(value));
    r
}

fn dressed(body: Body, h: &Heads) -> Response {
    let mut r = Response::new(body);
    let heads = r.headers_mut();
    let kind = HeaderValue::from_str(&h.kind).unwrap_or(HeaderValue::from_static("application/octet-stream"));
    heads.insert(header::CONTENT_TYPE, kind);
    heads.insert(
        header::CACHE_CONTROL,
        h.cache.map_or(NO_STORE, HeaderValue::from_static),
    );
    if let Some(name) = &h.save_as {
        let name = crate::plain_file(name);
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
            heads.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    if let Some(size) = h.size {
        heads.insert(header::CONTENT_LENGTH, size.into());
    }
    r
}

/// Pieces as they come. The one who makes them stops when the browser has left.
struct Pieces(mpsc::Receiver<Vec<u8>>);

impl http_body::Body for Pieces {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        self.0.poll_recv(cx).map(|p| p.map(|p| Ok(Frame::data(p.into()))))
    }
}

fn pieces(mut next: Parts) -> Body {
    let (to, from) = mpsc::channel(2);
    let home = journal::home();
    thread::spawn(move || {
        journal::work_for(home);
        while let Some(part) = next() {
            if to.blocking_send(part).is_err() {
                break;
            }
        }
    });
    Body::new(Pieces(from))
}

async fn send(r: Reply, only_heads: bool) -> Response {
    match r {
        Reply::Json(v) => said(200, &v),
        Reply::Said(status, v) => said(status, &v),
        Reply::Bytes(b, h) => dressed(b.into(), &h),
        Reply::Stream(_, h) if only_heads => dressed(Body::empty(), &h),
        Reply::Stream(parts, h) => dressed(pieces(parts), &h),
        Reply::File(path, mut h) => {
            let Ok(f) = tokio::fs::File::open(path).await else {
                return wrong(404, "not found");
            };
            h.size = f.metadata().await.ok().map(|m| m.len());
            dressed(Body::from_stream(ReaderStream::with_capacity(f, 1 << 16)), &h)
        }
    }
}

// ---- questions

/// The body, or the answer to one that is too large.
async fn body(b: Body, heads: &HeaderMap, most: usize) -> Result<Vec<u8>, Response> {
    let big = || with(wrong(413, "that file is too big"), header::CONNECTION, "close");
    let size = heads
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if size.is_some_and(|n| n > most) {
        return Err(big());
    }
    match Limited::new(b, most).collect().await {
        Ok(b) => Ok(b.to_bytes().into()),
        Err(e) if e.is::<LengthLimitError>() => Err(big()),
        Err(_) => Err(wrong(400, "the file did not arrive whole. Send it again")),
    }
}

/// Work that may take its time, away from the threads that listen.
async fn work<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(f).await.ok()
}

fn broke() -> Response {
    wrong(500, "Something went wrong.")
}

async fn any(State(app): State<Arc<App>>, asked: Asked<Body>) -> Response {
    let (parts, sent) = asked.into_parts();
    let path = percent(parts.uri.path());
    if path == "/health" {
        return said(200, &json!({"ok": true}));
    }
    let raw = |k: &str| parts.headers.get(k).map_or(&b""[..], HeaderValue::as_bytes);
    if path == "/terminal" {
        let known = subtle::ConstantTimeEq::ct_eq(raw("x-terminal-key"), app.terminal.as_bytes());
        return if bool::from(known) && parts.method == "POST" {
            terminal(app, raw("x-every") == b"1", sent, &parts.headers).await
        } else {
            wrong(403, "not allowed")
        };
    }
    if !bool::from(subtle::ConstantTimeEq::ct_eq(
        raw("x-engine-secret"),
        app.secret.as_bytes(),
    )) {
        return wrong(403, "not allowed");
    }
    let heads: HashMap<String, String> = parts
        .headers
        .iter()
        .map(|(k, v)| (k.as_str().into(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let method = parts.method.as_str().to_string();
    let reads = ["GET", "HEAD"].contains(&method.as_str());
    if let Some(ticket) = path.strip_prefix("/mcp/files/") {
        return agent_file(&app, ticket.into(), &method, sent, &parts.headers).await;
    }
    let query = parts.uri.query().unwrap_or_default().to_string();
    if path == "/mcp" {
        return mcp(
            &app,
            heads,
            &method,
            query.contains("tools=all"),
            None,
            sent,
            &parts.headers,
        )
        .await;
    }
    if let Some(rest) = path
        .strip_prefix("/api/v1")
        .filter(|r| r.is_empty() || r.starts_with('/'))
    {
        return mcp(&app, heads, &method, true, Some(rest.into()), sent, &parts.headers).await;
    }
    let private = raw("x-private") == b"1";
    if raw("x-person").is_empty() && !private {
        return match desk_of(&app, &heads) {
            Ok(_) => wrong(401, "sign in first"),
            Err(e) => wrong(403, e.words()),
        };
    }
    let sent = if reads {
        vec![]
    } else {
        match body(sent, &parts.headers, MAX_BODY).await {
            Ok(b) => b,
            Err(r) => return r,
        }
    };
    let only_heads = method == "HEAD";
    let done = work(move || {
        let desk = desk_of(&app, &heads)?;
        desk.enter()?;
        let query = url::form_urlencoded::parse(query.as_bytes());
        let r = Request {
            method,
            path,
            query: query.into_owned().filter(|(_, v)| !v.is_empty()).collect(),
            heads,
            body: sent,
            desk,
        };
        Ok(answer(&r, private))
    })
    .await;
    match done {
        Some(Ok(reply)) => send(reply, only_heads).await,
        Some(Err(Fail::Denied(why))) => wrong(403, &why),
        Some(Err(e)) => send(failed(&e, "server.request", ""), only_heads).await,
        None => {
            journal::line("server.request", &json!({"error": "runtime"}));
            broke()
        }
    }
}

fn desk_of(app: &Arc<App>, heads: &HashMap<String, String>) -> Res<Desk> {
    let say = |k: &str| heads.get(k).map_or("", String::as_str);
    app.desk(say("x-home"), say("x-may"), say("x-user"), &percent(say("x-name")))
}

/// A tool of ours, asked for in a terminal on this computer.
async fn terminal(app: Arc<App>, every: bool, sent: Body, heads: &HeaderMap) -> Response {
    let sent = match body(sent, heads, agents::MOST).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Ok(msg) = serde_json::from_slice::<Value>(&sent) else {
        return wrong(400, "that is not JSON");
    };
    match work(move || local::answer(&app, &msg, every)).await {
        Some(Some(r)) => said(200, &r),
        Some(None) => said(202, &Value::Null),
        None => broke(),
    }
}

/// Asks another program of ours on this computer. A tool holds its answer back for 45 seconds at most.
pub fn post(url: &str, heads: &[(&str, &str)], d: &Value) -> Option<(u16, Value)> {
    let mut ask = here(Duration::from_secs(120))
        .post(url)
        .header("Content-Type", "application/json");
    for (k, v) in heads {
        ask = ask.header(*k, *v);
    }
    let mut r = ask.send(d.to_string()).ok()?;
    let said = r.body_mut().with_config().limit(200 << 20).read_to_vec().ok()?;
    Some((r.status().as_u16(), serde_json::from_slice(&said).unwrap_or_default()))
}

/// Agents with a key: one MCP message, or with `plain` the same tools as plain web calls.
async fn mcp(
    app: &Arc<App>,
    heads: HashMap<String, String>,
    method: &str,
    every: bool,
    plain: Option<String>,
    sent: Body,
    raw: &HeaderMap,
) -> Response {
    let app = app.clone();
    let who = {
        let (app, heads) = (app.clone(), heads.clone());
        work(move || {
            let desk = desk_of(&app, &heads)?;
            if desk.home != NOBODY {
                desk.enter()?;
            }
            let auth = &app.agents.auth;
            // one that signed in at the web server, which checked it
            let key = match heads.get("x-agent").filter(|a| !a.is_empty()) {
                Some(id) => auth.of(&desk.home, &Value::Null, id)?,
                None => auth.agent(heads.get("authorization").map_or("", String::as_str))?,
            };
            Ok::<_, Fail>((key.filter(|k| k["home"] == desk.home.as_str()), desk))
        })
        .await
    };
    let (key, desk) = match who {
        Some(Ok(w)) => w,
        Some(Err(Fail::Denied(why))) => return wrong(403, &why),
        Some(Err(e)) => return send(failed(&e, "agents.failed", ""), false).await,
        None => return broke(),
    };
    let Some(key) = key else {
        let r = wrong(401, "a valid agent key is needed");
        return with(r, header::WWW_AUTHENTICATE, "Bearer");
    };
    if method != "POST" && plain.is_none() {
        return with(wrong(405, "use POST"), header::ALLOW, "POST");
    }
    let sent = match body(sent, raw, agents::MOST).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let method = method.to_string();
    let done = work(move || {
        let base = heads.get("x-app-url").cloned().unwrap_or_default();
        let call = agents::outside(desk, key, &base, every);
        if let Some(rest) = plain {
            let (status, said) = app.agents.web(&call, &method, &rest, &sent);
            return (status, Some(said));
        }
        app.agents.http(&call, &sent, &heads)
    })
    .await;
    match done {
        Some((status, Some(reply))) => said(status, &reply),
        Some((status, None)) => {
            let mut r = said(status, &Value::Null);
            *r.body_mut() = Body::empty();
            r
        }
        None => {
            journal::line("agents.failed", &json!({"error": "runtime"}));
            broke()
        }
    }
}

/// A file an agent sends or fetches with an address one of its tools gave it. The address is the permission.
async fn agent_file(app: &Arc<App>, ticket: String, method: &str, sent: Body, heads: &HeaderMap) -> Response {
    let app = app.clone();
    let done = match method {
        "GET" | "HEAD" => work(move || app.agents.fetch(&ticket)).await,
        "PUT" | "POST" => {
            if !app.agents.takes(&ticket) {
                let r = wrong(404, "this address has expired; ask the tool for a new one");
                return with(r, header::CONNECTION, "close");
            }
            let sent = match body(sent, heads, MAX_BODY).await {
                Ok(b) => b,
                Err(r) => return r,
            };
            work(move || app.agents.receive(&ticket, &sent).map(Reply::Json)).await
        }
        _ => return with(wrong(405, "use GET or PUT"), header::ALLOW, "GET, PUT"),
    };
    match done {
        Some(Ok(r)) => send(r, method == "HEAD").await,
        Some(Err(e)) => send(failed(&e, "agents.failed", ""), false).await,
        None => broke(),
    }
}

/// The app's own address on this computer, open for as long as this lives.
pub struct Door {
    pub port: u16,
    pub url: String,
    run: Option<Runtime>,
}

impl Drop for Door {
    /// Work that is still going must not hold up the end: it is written down, and taken up again after the next start.
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            run.shutdown_background();
        }
    }
}

impl Door {
    /// On this port, or 0 for any that is free.
    pub fn open(app: Arc<App>, port: u16) -> io::Result<Self> {
        let run = Runtime::new()?;
        let listener = run.block_on(tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)))?;
        let port = listener.local_addr()?.port();
        let router = Router::new().fallback(any).with_state(app);
        run.spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            port,
            url: format!("http://127.0.0.1:{port}"),
            run: Some(run),
        })
    }
}

// ---- the web server beside us

/// The person's own files, or a self-made certificate when STUDIO3D_HTTPS=1 (browsers warn once).
fn certificate(ctx: &Ctx) -> Res<Option<(String, String)>> {
    if let (Some(cert), Some(key)) = (set("STUDIO3D_TLS_CERT"), set("STUDIO3D_TLS_KEY")) {
        return Ok(Some((cert, key)));
    }
    if set("STUDIO3D_HTTPS").as_deref() != Some("1") {
        return Ok(None);
    }
    let [cert, key] = ["app-cert.pem", "app-key.pem"].map(|n| ctx.config.join(n));
    if !cert.exists() || !key.exists() {
        let mut names = vec!["DNS:localhost".to_string(), "IP:127.0.0.1".into()];
        let hosts = set("STUDIO3D_HOSTS").unwrap_or_default();
        names.extend(
            hosts
                .split(',')
                .map(str::trim)
                .filter(|h| !h.is_empty())
                .map(|h| format!("DNS:{h}")),
        );
        names.extend(lan_ip().map(|ip| format!("IP:{ip}")));
        // only this person may read the key
        let made = Command::new("/bin/sh")
            .args(["-c", "umask 077; exec openssl \"$@\"", "sh"])
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "825",
                "-subj",
                "/CN=print-app",
            ])
            .args(["-addext", &format!("subjectAltName={}", names.join(","))])
            .arg("-keyout")
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .output()?;
        if !made.status.success() {
            return crate::runtime("the certificate for HTTPS could not be made. Is openssl there?");
        }
    }
    let word = |p: &Path| p.to_string_lossy().into_owned();
    Ok(Some((word(&cert), word(&key))))
}

/// How often a look is taken, how many may fail in a row, how long one may take, and how long it gets to stop.
const EVERY: Duration = Duration::from_secs(15);
const MISSES: u32 = 4;
const WAIT: Duration = Duration::from_secs(10);
const GRACE: Duration = Duration::from_secs(5);

/// If the web server stops or no longer answers it is started again, while prints, models and printer connections in here carry on. If it
/// can't stay up, we give up, and whatever started us (Docker) starts everything afresh.
struct Keeper {
    closed: AtomicBool,
    answered: AtomicBool,
    health: String,
    every: Duration,
    wait: Duration,
}

fn code_of(s: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    s.code().unwrap_or_else(|| -s.signal().unwrap_or(1))
}

impl Keeper {
    fn run(self: &Arc<Self>, start: &mut dyn FnMut() -> io::Result<Child>) -> io::Result<i32> {
        let mut falls: Vec<Instant> = vec![];
        while !self.closed.load(SeqCst) {
            let mut child = start()?;
            // it stops by itself when its input closes, so it can't outlive us and keep the port
            let input = child.stdin.take();
            let child = Arc::new(Mutex::new(child));
            let over = Arc::new(AtomicBool::new(false));
            {
                let (me, child, over) = (self.clone(), child.clone(), over.clone());
                thread::spawn(move || me.watch(&child, &over));
            }
            let code = self.ended(&child)?;
            over.store(true, SeqCst);
            drop(input);
            if self.closed.load(SeqCst) {
                return Ok(0);
            }
            journal::line("server.web_stopped", &json!({"exit": code}));
            falls.retain(|t| t.elapsed() < Duration::from_secs(120));
            falls.push(Instant::now());
            if falls.len() >= 5 || falls.len() == 1 && !self.answered.load(SeqCst) {
                return Ok(if code == 0 { 1 } else { code });
            }
            eprintln!("the web server stopped ({code}); starting it again");
            self.rest(Duration::from_secs((falls.len() as u64 - 1).min(5)));
        }
        Ok(0)
    }

    fn rest(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end && !self.closed.load(SeqCst) {
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits until it ends. Once we are asked to stop, it gets a moment for it.
    fn ended(&self, child: &Mutex<Child>) -> io::Result<i32> {
        let (mut asked, mut killed) = (None::<Instant>, false);
        loop {
            {
                let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(s) = child.try_wait()? {
                    return Ok(code_of(s));
                }
                if self.closed.load(SeqCst) {
                    let since = *asked.get_or_insert_with(|| {
                        let pid = i32::try_from(child.id()).ok().and_then(rustix::process::Pid::from_raw);
                        if let Some(pid) = pid {
                            rustix::process::kill_process(pid, rustix::process::Signal::TERM).ok();
                        }
                        Instant::now()
                    });
                    if since.elapsed() > GRACE && !killed {
                        child.kill().ok(); // it keeps nothing, and Docker would kill all of us
                        killed = true;
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn watch(&self, child: &Mutex<Child>, over: &AtomicBool) {
        let (web, mut misses, mut up) = (here(self.wait), 0, false);
        while !over.load(SeqCst) && !self.closed.load(SeqCst) {
            self.pause(if up { self.every } else { Duration::from_millis(250) }, over);
            if over.load(SeqCst) || self.closed.load(SeqCst) {
                return;
            }
            if web.get(&self.health).call().is_ok_and(|r| r.status().is_success()) {
                (misses, up) = (0, true);
                self.answered.store(true, SeqCst);
            } else {
                misses += u32::from(up); // a slow first start is not a failure
            }
            if misses >= MISSES && !over.load(SeqCst) {
                eprintln!("the web server no longer answers");
                journal::line("server.web_silent", &json!({}));
                child.lock().unwrap_or_else(PoisonError::into_inner).kill().ok();
                return;
            }
        }
    }

    fn pause(&self, time: Duration, over: &AtomicBool) {
        let end = Instant::now() + time;
        while Instant::now() < end && !over.load(SeqCst) && !self.closed.load(SeqCst) {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// What tells us to stop: Docker, or Ctrl-C.
fn listen(run: &Runtime, keeper: &Arc<Keeper>) -> io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let _here = run.enter();
    let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    let keeper = keeper.clone();
    run.spawn(async move {
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
        }
        keeper.closed.store(true, SeqCst);
    });
    Ok(())
}

/// Runs the app here and the web server beside it, until either stops. Gives back the exit code.
pub fn serve(ctx: Ctx, port: u16, out: &Path, host: &str) -> Res<i32> {
    let Some(node) = program("node") else {
        return crate::runtime("Node.js 22.18 or newer is needed. Get it from https://nodejs.org");
    };
    let root = ctx.data.ancestors().nth(2).unwrap_or(&ctx.data).to_path_buf();
    if !root.join("web/dist/server/server.js").exists() {
        return crate::runtime("the screens are not built yet. Run: cd web && npm ci && npm run build");
    }
    log::begin(&ctx);
    let config = ctx.config.clone();
    fs::create_dir_all(&config)?;
    let app = App::new(ctx, out, None, None)?;
    let tls = certificate(&app.ctx)?;
    let web = Web {
        host: host.into(),
        port,
        tls: tls.is_some(),
    };
    WEB.set(web).ok();
    let door = Door::open(app.clone(), 0)?;
    local::open(&app, &door.url)?;
    let mut cmd = Command::new(node);
    cmd.arg("--disable-warning=ExperimentalWarning")
        .arg(root.join("web/serve.mjs"));
    cmd.stdin(Stdio::piped());
    cmd.envs([
        ("APP_PORT", port.to_string().as_str()),
        ("APP_HOST", host),
        ("NODE_ENV", "production"),
    ]);
    cmd.envs([
        ("ENGINE_URL", door.url.as_str()),
        ("ENGINE_SECRET", &app.secret),
        ("APP_PARENT", "1"),
    ]);
    cmd.env("APP_CONFIG", config);
    if let Some((cert, key)) = &tls {
        cmd.envs([("APP_TLS_CERT", cert), ("APP_TLS_KEY", key)]);
    }
    let keeper = Arc::new(Keeper {
        closed: AtomicBool::new(false),
        answered: AtomicBool::new(false),
        health: format!("http{}://127.0.0.1:{port}/health", if tls.is_some() { "s" } else { "" }),
        every: EVERY,
        wait: WAIT,
    });
    if let Some(run) = &door.run {
        listen(run, &keeper)?;
    }
    features::start(&app);
    let code = keeper.run(&mut || cmd.spawn());
    local::close(&app);
    let code = code?;
    app.end(code == 0);
    Ok(code)
}

impl App {
    /// Lets go of the printers and writes down what is still to be written.
    pub fn end(&self, well: bool) {
        if let Err(e) = self.ask("printer.close_all", json!({})) {
            eprintln!("the printers were not let go: {}", e.words());
        }
        self.agents.auth.write_all();
        if well {
            journal::line("server.stopped", &json!({}));
        }
        log::close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::atomic::AtomicUsize;

    /// Looks after a program that only sleeps. Its address answers every call but these.
    fn keeper(silent: std::ops::Range<usize>) -> Arc<Keeper> {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let health = format!("http://{}/health", door.local_addr().unwrap());
        thread::spawn(move || {
            let mut kept = vec![];
            for (n, mut call) in door.incoming().flatten().enumerate() {
                let _ = call.read(&mut [0; 1024]);
                if silent.contains(&n) {
                    kept.push(call);
                } else {
                    call.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .ok();
                }
            }
        });
        Arc::new(Keeper {
            closed: AtomicBool::new(false),
            answered: AtomicBool::new(false),
            health,
            every: Duration::from_millis(50),
            wait: Duration::from_millis(100),
        })
    }

    fn run(keeper: &Arc<Keeper>, script: &'static str) -> (thread::JoinHandle<i32>, Arc<AtomicUsize>) {
        let (starts, keeper) = (Arc::new(AtomicUsize::new(0)), keeper.clone());
        let n = starts.clone();
        let t = thread::spawn(move || {
            let mut start = || {
                n.fetch_add(1, SeqCst);
                Command::new("sh").args(["-c", script]).stdin(Stdio::piped()).spawn()
            };
            keeper.run(&mut start).unwrap()
        });
        (t, starts)
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < end, "that never happened");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_web_server_that_hangs_is_started_again() {
        let keeper = keeper(2..2 + MISSES as usize);
        let (t, starts) = run(&keeper, "exec sleep 60");
        until(|| starts.load(SeqCst) == 2);
        keeper.closed.store(true, SeqCst);
        assert_eq!(t.join().unwrap(), 0);
    }

    #[test]
    fn a_few_looks_that_fail_are_not_enough() {
        let keeper = keeper(2..1 + MISSES as usize);
        let (t, starts) = run(&keeper, "exec sleep 60");
        thread::sleep(Duration::from_secs(1));
        keeper.closed.store(true, SeqCst);
        assert_eq!((t.join().unwrap(), starts.load(SeqCst)), (0, 1));
    }

    #[test]
    fn one_that_will_not_stop_is_stopped() {
        let keeper = keeper(0..0);
        let (t, starts) = run(&keeper, "trap '' TERM; while :; do sleep 0.1; done");
        until(|| keeper.answered.load(SeqCst));
        let began = Instant::now();
        keeper.closed.store(true, SeqCst);
        assert_eq!((t.join().unwrap(), starts.load(SeqCst)), (0, 1));
        assert!(began.elapsed() < GRACE + Duration::from_secs(3));
    }

    #[test]
    fn one_that_never_comes_up_is_given_up() {
        let (t, starts) = run(&keeper(0..1000), "exit 3");
        assert_eq!((t.join().unwrap(), starts.load(SeqCst)), (3, 1));
    }
}
