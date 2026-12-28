mod dedup;
mod discovery;
mod disks;
mod engine;
mod events;
mod health;
mod idle;
mod images;
mod incremental;
mod integrity;
mod lifecycle;
mod parts;
mod reserve;
mod snapshot;
mod storage;

use anyhow::{Context, Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use aws_lc_rs::digest::{SHA256, digest};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use axum_server::tls_rustls::RustlsConfig;
use disks::{Action, Disk, Store};
use rusqlite::OptionalExtension;
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::Deserialize;
use serde_json::json;
use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

fn token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

struct App {
    store: Store,
    images: images::Scan,
    integrity: Option<integrity::Job>,
    snapshot: Option<snapshot::Job>,
    optimizer: dedup::Optimizer,
    idle: idle::Idle,
    setup: Option<String>,
    web: Session,
    desktop: Session,
    next_login: Instant,
    origin: String,
}
type Shared = Arc<Mutex<App>>;
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Request {
    Status,
    Login {
        password: String,
        code: Option<String>,
    },
    DesktopLogin {
        password: String,
    },
    Logout,
    Dashboard,
    Optimize {
        apply: bool,
    },
    CancelOptimization,
    Snapshot {
        request: snapshot::Request,
    },
    Integrity {
        id: i64,
        confirm: Option<String>,
    },
    CancelIntegrity {
        id: i64,
    },
    Schedule {
        daily: String,
        timezone: Option<String>,
        #[serde(default)]
        idle_minutes: u32,
    },
    Scan {
        #[serde(default)]
        compare: bool,
    },
    Images,
    Cleanup {
        id: String,
        action: images::Action,
        confirm: Option<String>,
    },
    Change {
        request: Action,
    },
}

type Session = Option<(String, Instant)>;

fn windows_client(web: &std::path::Path) -> bool {
    let downloads = web.join("downloads/windows");
    [
        "Portable-x64.exe",
        "Setup-x64.exe",
        "Notices.txt",
        "SHA256SUMS.txt",
    ]
    .iter()
    .all(|suffix| {
        downloads
            .join(format!("TgtDock-Client-{suffix}"))
            .metadata()
            .is_ok_and(|file| file.is_file() && file.len() > 0)
    })
}

fn desktop_allowed(req: &Request) -> bool {
    matches!(
        req,
        Request::Status
            | Request::Logout
            | Request::Dashboard
            | Request::Change {
                request: Action::Create { .. }
                    | Action::Publish { .. }
                    | Action::Grow {
                        overcommit: false,
                        ..
                    }
            }
    )
}

fn authenticated(headers: &HeaderMap, session: &Session) -> bool {
    let Some((token, expiry)) = session else {
        return false;
    };
    Instant::now() < *expiry
        && headers
            // HTTP/2 may split one cookie list across several header fields.
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|h| h.to_str().ok())
            .flat_map(|cookies| cookies.split(';'))
            .filter_map(|s| s.trim().strip_prefix("__Host-td="))
            .any(|v| bool::from(v.as_bytes().ct_eq(token.as_bytes())))
}
fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error":message}))).into_response()
}
fn cookie(value: &str, seconds: u32) -> Response {
    (
        [(
            header::SET_COOKIE,
            format!(
                "__Host-td={value}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age={seconds}"
            ),
        )],
        Json(json!({"ok":true})),
    )
        .into_response()
}
impl App {
    fn optimize(&mut self, apply: bool, selection: Option<&idle::Selection>) -> Result<()> {
        ensure!(!self.images.comparing(), "Stop image comparison first");
        self.images = images::Scan::default();
        self.optimizer.start(&self.store, apply, selection)
    }
    fn finish_scan(&mut self, stop: bool) -> Result<()> {
        if self.snapshot.as_ref().is_some_and(|j| stop || j.done()) {
            self.snapshot.take().unwrap().finish(&self.store, stop)?;
        }
        if self
            .integrity
            .as_ref()
            .is_some_and(|job| stop || job.done())
        {
            self.integrity.take().unwrap().finish(&self.store, stop)?;
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<()> {
        self.finish_scan(false)?;
        self.optimizer.finish(false);
        if self.store.stopping.load(Ordering::Acquire)
            || !health::healthy()
            || self.setup.is_some()
            || self.optimizer.running()
            || self.integrity.is_some()
            || self.snapshot.is_some()
            || self.images.comparing()
        {
            return Ok(());
        }
        let schedule = dedup::read_schedule(&self.store.db)?;
        if schedule.2 != 0 {
            let selected = self.idle.poll(&self.store, schedule.2)?;
            if !selected.is_empty() {
                self.optimize(true, Some(&selected))?;
            }
        } else if dedup::due(
            &self.store.db,
            schedule,
            std::time::SystemTime::now().into(),
        )? {
            self.optimize(true, None)?;
        }
        Ok(())
    }
    fn request(&mut self, headers: HeaderMap, req: Request) -> Result<Response> {
        if headers.get(header::ORIGIN).and_then(|h| h.to_str().ok()) != Some(&self.origin)
            || headers.get("x-tgtdock").is_none_or(|v| v != "1")
        {
            return Ok(error(StatusCode::FORBIDDEN, "Invalid management origin"));
        }
        if self.store.stopping.load(Ordering::Acquire) {
            return Ok(error(StatusCode::SERVICE_UNAVAILABLE, "Service stopping"));
        }
        let web = authenticated(&headers, &self.web);
        let desktop = authenticated(&headers, &self.desktop);
        let logged = web || desktop;
        let desktop_login = matches!(req, Request::DesktopLogin { .. });
        if desktop_login && self.setup.is_some() {
            return Ok(error(
                StatusCode::FORBIDDEN,
                "Complete setup in the dashboard",
            ));
        }
        match req {
            Request::Status => Ok(Json(json!({"setup":self.setup.is_some(),"logged":logged,
                    "windows_client":windows_client(std::path::Path::new("/app/web"))}))
            .into_response()),
            Request::Login { .. } | Request::DesktopLogin { .. } => {
                let (password, code) = match req {
                    Request::Login { password, code } => (password, code),
                    Request::DesktopLogin { password } => (password, None),
                    _ => unreachable!(),
                };
                if self.next_login > Instant::now() {
                    return Ok(error(
                        StatusCode::TOO_MANY_REQUESTS,
                        "Wait two seconds before retrying",
                    ));
                }
                self.next_login = Instant::now() + Duration::from_secs(2);
                let denied = || {
                    error(
                        StatusCode::UNAUTHORIZED,
                        "Invalid administrator credentials",
                    )
                };
                if !(12..=128).contains(&password.len()) {
                    return Ok(denied());
                }
                if let Some(setup) = &self.setup {
                    if !bool::from(
                        setup
                            .as_bytes()
                            .ct_eq(code.as_deref().unwrap_or_default().as_bytes()),
                    ) {
                        return Ok(denied());
                    }
                    let hash = Argon2::default()
                        .hash_password(
                            password.as_bytes(),
                            &SaltString::encode_b64(uuid::Uuid::new_v4().as_bytes())
                                .expect("16 byte salt"),
                        )
                        .map_err(|_| anyhow::anyhow!("Password hashing failed"))?
                        .to_string();
                    let tx = self.store.db.transaction()?;
                    tx.execute("INSERT INTO admin VALUES (1,?)", [hash])?;
                    ensure!(
                        tx.execute(
                            "UPDATE lifecycle SET enrolled=1 WHERE id=1 AND enrolled=0",
                            []
                        )? == 1,
                        "Invalid enrollment state"
                    );
                    tx.commit()?;
                    self.setup = None;
                } else {
                    let hash: String =
                        self.store
                            .db
                            .query_row("SELECT hash FROM admin WHERE id=1", [], |r| r.get(0))?;
                    let parsed = PasswordHash::new(&hash)
                        .map_err(|_| anyhow::anyhow!("Invalid password record"))?;
                    if Argon2::default()
                        .verify_password(password.as_bytes(), &parsed)
                        .is_err()
                    {
                        return Ok(denied());
                    }
                }
                let key = token();
                let session = Some((key.clone(), Instant::now() + Duration::from_secs(3600)));
                if desktop_login {
                    self.desktop = session;
                } else {
                    self.images = images::Scan::default();
                    self.web = session;
                }
                Ok(cookie(&key, 3600))
            }
            _ if !logged => Ok(error(StatusCode::UNAUTHORIZED, "Sign in again")),
            _ if !web && !desktop_allowed(&req) => {
                Ok(error(StatusCode::FORBIDDEN, "Use the dashboard"))
            }
            Request::Logout => {
                if web {
                    self.images = images::Scan::default();
                    self.web = None;
                } else {
                    self.desktop = None;
                }
                Ok(cookie("", 0))
            }
            Request::Dashboard => {
                self.finish_scan(false)?;
                let mut data = self.store.dashboard()?;
                data["scan"] = json!(
                    self.integrity
                        .as_ref()
                        .map(integrity::Job::progress)
                        .or_else(|| self.snapshot.as_ref().map(snapshot::Job::progress))
                );
                data["optimization"] = self.optimizer.view(&self.store.db)?;
                data["setup_code_present"] =
                    json!(env::var_os("SETUP_CODE").is_some_and(|code| !code.is_empty()));
                Ok(Json(data).into_response())
            }
            Request::CancelOptimization => {
                if self.optimizer.running() {
                    self.idle.pause();
                }
                self.optimizer.cancel();
                Ok(Json(json!({"ok":true})).into_response())
            }
            Request::CancelIntegrity { id } => {
                if let Some(job) = &self.integrity {
                    job.cancel(id);
                }
                if let Some(job) = &self.snapshot {
                    job.cancel(id);
                }
                Ok(Json(json!({"ok":true})).into_response())
            }
            _ if self.snapshot.is_some() => Ok(error(
                StatusCode::CONFLICT,
                "Snapshot operation in progress",
            )),
            _ if self.integrity.is_some() => {
                Ok(error(StatusCode::CONFLICT, "Integrity check in progress"))
            }
            _ if !health::healthy() => Ok(error(StatusCode::CONFLICT, "TGT unavailable")),
            _ if self.optimizer.running() => {
                Ok(error(StatusCode::CONFLICT, "Optimization in progress"))
            }
            Request::Snapshot { request } => {
                if self.images.comparing() {
                    return Ok(error(StatusCode::CONFLICT, "Stop image comparison first"));
                }
                self.images = images::Scan::default();
                Ok(image_response(
                    snapshot::Job::start(&self.store, request).map(|job| {
                        self.snapshot = job;
                        json!({"ok":true})
                    }),
                ))
            }
            Request::Integrity { id, confirm } => {
                if self.images.comparing() {
                    return Ok(error(StatusCode::CONFLICT, "Stop image comparison first"));
                }
                self.images = images::Scan::default();
                Ok(image_response(
                    integrity::Job::start(&self.store, id, confirm.as_deref()).map(|job| {
                        self.integrity = Some(job);
                        json!({"ok":true})
                    }),
                ))
            }
            Request::Optimize { apply } => Ok(image_response(
                self.optimize(apply, None).map(|_| json!({"ok":true})),
            )),
            Request::Schedule {
                daily,
                timezone,
                idle_minutes,
            } => Ok(image_response(
                dedup::schedule(&self.store.db, &daily, timezone.as_deref(), idle_minutes).map(
                    |_| {
                        self.idle = idle::Idle::default();
                        json!({"ok":true})
                    },
                ),
            )),
            Request::Scan { compare } => {
                Ok(image_response(self.images.start(&self.store, compare)))
            }
            Request::Images => Ok(image_response(self.images.results())),
            Request::Cleanup {
                id,
                action,
                confirm,
            } => Ok(image_response(self.images.cleanup(
                &self.store,
                &id,
                action,
                confirm.as_deref(),
            ))),
            Request::Change { request } => {
                self.images = images::Scan::default();
                match self.store.change(request) {
                    Ok(()) => Ok(Json(json!({"ok":true})).into_response()),
                    Err(err) => Ok(error(StatusCode::CONFLICT, &err.to_string())),
                }
            }
        }
    }
}
fn image_response(result: Result<serde_json::Value>) -> Response {
    match result {
        Ok(data) => Json(data).into_response(),
        Err(err) => error(StatusCode::CONFLICT, &err.to_string()),
    }
}
async fn api(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<Request>) -> Response {
    match tokio::task::spawn_blocking(move || {
        app.lock()
            .map_err(|_| anyhow::anyhow!("Lock unavailable"))?
            .request(headers, req)
    })
    .await
    {
        Ok(Ok(reply)) => reply,
        _ => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Cannot access service state",
        ),
    }
}

fn address(key: &str, default: u16) -> Result<SocketAddrV4> {
    let ip: Ipv4Addr = env::var(format!("{key}_IP"))?.parse()?;
    let port = env::var(format!("{key}_PORT"))
        .unwrap_or_else(|_| default.to_string())
        .parse()?;
    ensure!(
        port >= 1024 && !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast(),
        "Choose a specific local IP and a non-privileged port"
    );
    Ok(SocketAddrV4::new(ip, port))
}
fn certificate_fingerprint(pem: &[u8]) -> Result<String> {
    let leaf = CertificateDer::from_pem_slice(pem)?;
    Ok(digest(&SHA256, leaf.as_ref())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":"))
}

async fn tls(ip: Ipv4Addr) -> Result<RustlsConfig> {
    let dir = Path::new(storage::CONFIG);
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    if !cert.try_exists()? && !key.try_exists()? {
        let pair = rcgen::generate_simple_self_signed(vec![ip.to_string()])?;
        fs::write(&key, pair.signing_key.serialize_pem())?;
        fs::write(&cert, pair.cert.pem())?;
    }
    let pem = fs::read(cert)?;
    let fingerprint = certificate_fingerprint(&pem)?;
    let config = RustlsConfig::from_pem(pem, fs::read(key)?).await?;
    println!("WebUI certificate SHA-256: {fingerprint}");
    Ok(config)
}

fn main() -> Result<()> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--health")) {
        std::process::exit(i32::from(!health::healthy()));
    }
    serve()
}

#[tokio::main]
async fn serve() -> Result<()> {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("install TLS provider");
    let web = address("WEB", 8326)?;
    let portal = address("ISCSI", 3260)?;
    ensure!(web != portal, "Web and iSCSI addresses must differ");
    let origin = format!("https://{web}");
    let (db, lock) = storage::state()?;
    let setup = if db
        .query_row("SELECT 1 FROM admin", [], |_| Ok(()))
        .optional()?
        .is_none()
    {
        let code = env::var("SETUP_CODE").context("Set SETUP_CODE for initial enrollment")?;
        ensure!(
            code.trim().len() >= 16,
            "Choose a random setup code of at least 16 characters"
        );
        Some(code)
    } else {
        None
    };
    let locations = storage::Location::load(&db)?;
    let (events, _receiver) = events::Events::start()?;
    let stopping = Arc::new(AtomicBool::new(false));
    let store = Store {
        stopping: stopping.clone(),
        events,
        tcp: disks::TcpPolicy::load(),
        db,
        locations,
        portal: portal.to_string(),
    };
    let tls = tls(*web.ip()).await?;
    let listener = std::net::TcpListener::bind(web).context("Management address unavailable")?;
    listener.set_nonblocking(true)?;
    let control = storage::control_lock()?;
    lifecycle::begin(&store.db)?;
    let mut supervisor =
        health::Supervisor::start(&store, portal, lock.try_clone()?, control.try_clone()?)?;
    store.restore()?;
    supervisor.heartbeat()?;
    lifecycle::transition(&store.db, "recovering", "running")?;
    store.events.send("started", 0, "-");
    let app = Arc::new(Mutex::new(App {
        store,
        images: images::Scan::default(),
        integrity: None,
        snapshot: None,
        optimizer: dedup::Optimizer::default(),
        idle: idle::Idle::default(),
        setup,
        web: None,
        desktop: None,
        next_login: Instant::now(),
        origin,
    }));
    let (drain, done) = std::sync::mpsc::channel();
    let monitored = app.clone();
    let monitor = std::thread::Builder::new().spawn(move || supervisor.run(monitored, done))?;
    let router=Router::new().route("/api",post(api)).fallback_service(ServeDir::new("/app/web"))
        .layer(DefaultBodyLimit::max(4096))
        .layer(SetResponseHeaderLayer::overriding(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'")))
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL,HeaderValue::from_static("no-store")))
        .with_state(app.clone());
    let maintenance = app.clone();
    let (stop_timer, stopped) = std::sync::mpsc::channel::<()>();
    let timer = std::thread::Builder::new().spawn(move || {
        while matches!(
            stopped.recv_timeout(Duration::from_secs(1)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ) {
            if let Ok(mut app) = maintenance.lock()
                && let Err(err) = app.tick()
            {
                eprintln!("Optimization scheduler: {err:#}");
            }
        }
    })?;
    let handle = axum_server::Handle::new();
    let stop = handle.clone();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let requested = stopping.clone();
    tokio::spawn(async move {
        tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}};
        requested.store(true, Ordering::Release);
        health::invalidate();
        stop.graceful_shutdown(Some(Duration::from_secs(12)));
        tokio::time::sleep(Duration::from_secs(30)).await;
        eprintln!(
            "Warning: shutdown still pending after 30s. Disconnect iSCSI clients cleanly. Docker may force-stop the container at its stop timeout, risking data loss."
        );
    });
    let _advertisement = discovery::advertise(web);
    println!("TgtDock listening on https://{web}; portal {portal}");
    axum_server::from_tcp_rustls(listener, tls)?
        .handle(handle)
        .serve(router.into_make_service())
        .await?;
    drop(stop_timer);
    timer
        .join()
        .map_err(|_| anyhow::anyhow!("Scheduler stopped"))?;
    {
        let mut guard = app
            .lock()
            .map_err(|_| anyhow::anyhow!("Lock unavailable"))?;
        guard.images = images::Scan::default();
        guard.optimizer.finish(true);
        if guard.finish_scan(true).is_err() {
            eprintln!("Integrity check incomplete");
        }
        guard.store.events.send("shutdown", 0, "-");
    }
    drop(drain);
    let drained = monitor
        .join()
        .map_err(|_| anyhow::anyhow!("Engine supervisor stopped"))??;
    storage::clear_socket()?;
    let guard = app
        .lock()
        .map_err(|_| anyhow::anyhow!("Lock unavailable"))?;
    if !drained {
        guard.store.events.send("engine", 0, "-");
    }
    lifecycle::finish(&guard.store, drained && stopping.load(Ordering::Acquire))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_only_the_first_certificates_decoded_bytes() {
        let chain = b"-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n\
                      -----BEGIN CERTIFICATE-----\nZGVm\n-----END CERTIFICATE-----\n";
        assert_eq!(
            certificate_fingerprint(chain).unwrap(),
            "BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD"
        );
        assert!(certificate_fingerprint(b"not a certificate").is_err());
    }

    #[test]
    fn advertises_only_complete_client_bundles() {
        let web = tempfile::tempdir().unwrap();
        let dir = web.path().join("downloads/windows");
        fs::create_dir_all(&dir).unwrap();
        for suffix in [
            "Setup-x64.exe",
            "Portable-x64.exe",
            "Notices.txt",
            "SHA256SUMS.txt",
        ] {
            assert!(!windows_client(web.path()));
            fs::write(dir.join(format!("TgtDock-Client-{suffix}")), b"fixture").unwrap();
        }
        assert!(windows_client(web.path()));
        fs::write(dir.join("TgtDock-Client-Setup-x64.exe"), b"").unwrap();
        assert!(!windows_client(web.path()));
    }

    #[test]
    fn desktop_session_is_independent_and_restricted() {
        let web = Some(("web".into(), Instant::now() + Duration::from_secs(60)));
        let mut desktop = Some(("app".into(), Instant::now() + Duration::from_secs(60)));
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("__Host-td=app"));
        assert!(authenticated(&headers, &desktop));
        assert!(!authenticated(&headers, &web));
        desktop.take();
        assert!(!authenticated(&headers, &desktop));
        headers.insert(header::COOKIE, HeaderValue::from_static("__Host-td=web"));
        assert!(authenticated(&headers, &web));
        assert!(desktop_allowed(&Request::Dashboard));
        assert!(desktop_allowed(&Request::Change {
            request: Action::Publish { id: 1 }
        }));
        assert!(!desktop_allowed(&Request::Change {
            request: Action::Unpublish { id: 1 }
        }));
        for overcommit in [false, true] {
            let req = Request::Change {
                request: Action::Grow {
                    id: 1,
                    gib: 12,
                    overcommit,
                },
            };
            assert_eq!(desktop_allowed(&req), !overcommit);
        }
        assert!(!desktop_allowed(&Request::Images));
    }

    #[test]
    fn authenticates_combined_and_split_cookie_fields() {
        let session = Some(("current".into(), Instant::now() + Duration::from_secs(60)));
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("other=1"));
        assert!(!authenticated(&headers, &session));
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("__Host-td=current"),
        );
        assert!(authenticated(&headers, &session));
        assert!(!authenticated(&headers, &None));
        let expired = Some(("current".into(), Instant::now()));
        assert!(!authenticated(&headers, &expired));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("other=1; __Host-td=current"),
        );
        assert!(authenticated(&headers, &session));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("other=1; __Host-td=stale"),
        );
        assert!(!authenticated(&headers, &session));
    }
}
