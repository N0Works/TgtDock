use anyhow::{Context, Result, bail, ensure};
use keyring::Entry;
use rand::distr::{Alphanumeric, SampleString};
use reqwest::{Certificate, StatusCode, blocking::Client, header, redirect::Policy, tls::TlsInfo};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};

#[derive(Clone, Deserialize)]
pub struct Disk {
    pub id: i64,
    pub name: String,
    pub client: String,
    pub ip: Ipv4Addr,
    pub target: String,
    pub user: String,
    pub state: String,
    pub size: u64,
    pub split: Option<Split>,
}

#[derive(Clone, Deserialize, PartialEq)]
pub struct Split {
    part_gib: u64,
    locations: Vec<String>,
}

impl Disk {
    pub fn experimental_growth(&self) -> bool {
        self.split.is_some() && matches!(self.state.as_str(), "published" | "connected")
    }

    pub fn can_grow(&self) -> bool {
        self.size > 0
            && self.size.is_multiple_of(1 << 30)
            && self.size < 65536 << 30
            && (self.state == "offline" || self.experimental_growth())
    }

    pub fn check_growth(&self, gib: u64) -> Result<()> {
        ensure!(
            self.can_grow() && gib > self.size >> 30 && gib <= 65536,
            "growth"
        );
        Ok(())
    }

    pub fn serial(&self) -> Result<&str> {
        let key = self
            .target
            .strip_prefix("iqn.2026-01.local.tgtdock:")
            .context("identity")?;
        ensure!(
            key.len() == 32
                && key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && self.id > 0
                && self.user == format!("td{}", self.id),
            "identity"
        );
        Ok(&key[..16])
    }
}

#[derive(Clone, Deserialize)]
pub struct Location {
    pub id: String,
    pub free: Option<u64>,
    sparse: bool,
    read_only: bool,
    release_only: bool,
}
impl Location {
    pub fn usable(&self) -> bool {
        self.sparse && !self.read_only && !self.release_only && self.free.unwrap_or(0) > 64 << 20
    }
}

#[derive(Clone, Deserialize)]
pub struct Dashboard {
    pub portal: SocketAddrV4,
    pub ready: bool,
    pub locations: Vec<Location>,
    pub disks: Vec<Disk>,
}

impl Dashboard {
    pub fn check(&self, portal: SocketAddrV4, selected: &Disk, state: &str) -> Result<()> {
        selected.serial()?;
        let mut matches = self
            .disks
            .iter()
            .filter(|d| d.target == selected.target || d.id == selected.id);
        let d = matches.next().context("identity")?;
        ensure!(
            self.ready
                && self.portal == portal
                && matches.next().is_none()
                && d.target == selected.target
                && d.id == selected.id
                && d.name == selected.name
                && d.client == selected.client
                && d.ip == selected.ip
                && d.size == selected.size
                && d.split == selected.split
                && d.user == selected.user
                && d.state == state,
            "identity"
        );
        Ok(())
    }
}

#[derive(Clone)]
pub struct Api {
    http: Client,
    origin: String,
    cookie: String,
    pin: String,
}

fn entry(service: &str, account: &str) -> Result<Entry> {
    Entry::new(service, account).map_err(|_| anyhow::anyhow!("vault"))
}

fn saved(entry: &Entry) -> Result<Option<String>> {
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => bail!("vault"),
    }
}

pub fn normalize(pin: &str) -> Result<String> {
    let hex = pin.trim().replace(':', "").to_ascii_lowercase();
    ensure!(
        hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "pin_format"
    );
    Ok(hex)
}

fn fingerprint(der: &[u8]) -> String {
    format!("{:x}", Sha256::digest(der))
}

fn client() -> reqwest::blocking::ClientBuilder {
    Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(30))
}

fn check_response(code: StatusCode, signed_in: bool) -> Result<()> {
    match code {
        StatusCode::OK => Ok(()),
        StatusCode::UNAUTHORIZED if signed_in => bail!("expired"),
        StatusCode::UNAUTHORIZED => bail!("login"),
        StatusCode::FORBIDDEN => bail!("forbidden"),
        StatusCode::TOO_MANY_REQUESTS => bail!("limited"),
        StatusCode::UNPROCESSABLE_ENTITY if !signed_in => bail!("version"),
        _ => bail!("server"),
    }
}

impl Api {
    pub fn login(address: SocketAddrV4, pin: String, password: String) -> Result<Self> {
        ensure!(
            address.port() >= 1024
                && !address.ip().is_unspecified()
                && !address.ip().is_multicast(),
            "address"
        );
        let origin = format!("https://{address}");
        let trust = entry("TgtDock TLS", &origin)?;
        let pin = if pin.trim().is_empty() {
            saved(&trust)?.context("pin")?
        } else {
            normalize(&pin)?
        };
        // A credential-free HEAD obtains the self-signed leaf. Never reuse this client for API calls.
        let probe = client()
            .danger_accept_invalid_certs(true)
            .tls_info(true)
            .build()?
            .head(&origin)
            .send()
            .context("network")?;
        let der = probe
            .extensions()
            .get::<TlsInfo>()
            .and_then(TlsInfo::peer_certificate)
            .context("pin")?;
        ensure!(fingerprint(der) == pin, "mismatch");
        let http = client()
            .tls_built_in_root_certs(false)
            .add_root_certificate(Certificate::from_der(der)?)
            .build()
            .context("network")?;
        let mut api = Self {
            http,
            origin,
            pin,
            cookie: String::new(),
        };
        let (_, cookie) = api.post(json!({"op":"desktoplogin", "password":password}))?;
        api.cookie = cookie.context("server")?;
        trust
            .set_password(&api.pin)
            .map_err(|_| anyhow::anyhow!("vault"))?;
        Ok(api)
    }

    fn post(&self, data: Value) -> Result<(Value, Option<String>)> {
        let mut req = self
            .http
            .post(format!("{}/api", self.origin))
            .header(header::ORIGIN, &self.origin)
            .header("X-TgtDock", "1")
            .json(&data);
        if !self.cookie.is_empty() {
            req = req.header(header::COOKIE, &self.cookie);
        }
        let response = req.send().context("network")?;
        check_response(response.status(), !self.cookie.is_empty())?;
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .filter(|s| {
                s.strip_prefix("__Host-td=")
                    .is_some_and(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            })
            .map(str::to_owned);
        Ok((
            serde_json::from_reader(response.take(8 << 20)).context("server")?,
            cookie,
        ))
    }

    pub fn dashboard(&self) -> Result<Dashboard> {
        let d: Dashboard =
            serde_json::from_value(self.post(json!({"op":"dashboard"}))?.0).context("server")?;
        ensure!(
            d.portal.port() >= 1024
                && !d.portal.ip().is_unspecified()
                && !d.portal.ip().is_multicast()
                && !d.portal.ip().is_broadcast(),
            "identity"
        );
        Ok(d)
    }

    pub fn logout(&self) -> Result<()> {
        self.post(json!({"op":"logout"}))?;
        Ok(())
    }

    fn vault(&self, name: &str) -> Result<Entry> {
        entry(&format!("TgtDock CHAP {} {}", self.origin, self.pin), name)
    }

    pub fn secret(&self, disk: &Disk) -> Result<String> {
        saved(&self.vault(&disk.target)?)?
            .or(saved(&self.vault(&format!("pending-{}", disk.name))?)?)
            .context("chap")
    }

    pub fn remember(&self, disk: &Disk, secret: &str) -> Result<()> {
        self.vault(&disk.target)?
            .set_password(secret)
            .map_err(|_| anyhow::anyhow!("vault"))?;
        let pending = self.vault(&format!("pending-{}", disk.name))?;
        if saved(&pending)?.as_deref() == Some(secret) {
            let _ = pending.delete_credential();
        }
        Ok(())
    }

    pub fn create(
        &self,
        dashboard: &Dashboard,
        name: &str,
        location: &str,
        gib: u64,
        client: &str,
        ip: Ipv4Addr,
    ) -> Result<Disk> {
        ensure!(
            (1..=48).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                && gib > 0
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_broadcast(),
            "input"
        );
        let fresh = self.dashboard()?;
        ensure!(
            fresh.ready
                && fresh.portal == dashboard.portal
                && !fresh
                    .disks
                    .iter()
                    .any(|d| d.name.eq_ignore_ascii_case(name))
                && fresh
                    .locations
                    .iter()
                    .any(|l| l.id == location && l.usable()),
            "identity"
        );
        // Save before the mutation so losing the response cannot lose the only copy of CHAP.
        let pending = self.vault(&format!("pending-{name}"))?;
        let secret = match saved(&pending)? {
            Some(secret) => secret,
            None => {
                let secret = Alphanumeric.sample_string(&mut rand::rng(), 16);
                pending
                    .set_password(&secret)
                    .map_err(|_| anyhow::anyhow!("vault"))?;
                secret
            }
        };
        self.post(json!({"op":"change","request":{"action":"create","name":name,"location":location,"gib":gib,
            "client":client,"ip":ip,"secret":secret}}))?;
        let after = self.dashboard()?;
        let disk = after
            .disks
            .iter()
            .find(|d| d.name == name)
            .context("identity")?;
        after.check(fresh.portal, disk, "offline")?;
        ensure!(
            disk.client == client && disk.ip == ip && Some(disk.size) == gib.checked_mul(1 << 30),
            "identity"
        );
        self.remember(disk, &secret)?;
        Ok(disk.clone())
    }

    pub fn grow(&self, portal: SocketAddrV4, disk: &Disk, gib: u64) -> Result<Dashboard> {
        disk.check_growth(gib)?;
        self.dashboard()?.check(portal, disk, &disk.state)?;
        self.post(json!({"op":"change", "request":{"action":"grow", "id":disk.id, "gib":gib, "overcommit":false}}))?;
        // Never replay a mutation after an uncertain response or a change of session state.
        let after = self.dashboard().context("partial")?;
        let mut expected = disk.clone();
        expected.size = gib << 30;
        after
            .check(portal, &expected, &disk.state)
            .context("partial")?;
        Ok(after)
    }

    pub fn publish(&self, id: i64) -> Result<()> {
        self.post(json!({"op":"change","request":{"action":"publish","id":id}}))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_in_failures_have_distinct_recovery_actions() {
        for (status, signed_in, reason) in [
            (401, false, "login"),
            (401, true, "expired"),
            (403, false, "forbidden"),
            (429, false, "limited"),
            (422, false, "version"),
            (422, true, "server"),
        ] {
            assert_eq!(
                check_response(StatusCode::from_u16(status).unwrap(), signed_in)
                    .unwrap_err()
                    .to_string(),
                reason
            );
        }
    }
    #[test]
    fn pinned_login_and_cookie_roundtrip() {
        use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            sync::Arc,
        };
        keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
        let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let pin = fingerprint(cert.cert.der());
        #[expect(
            deprecated,
            reason = "Match reqwest's ring provider on this loopback-only test server"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let tls = Arc::new(
            ServerConfig::builder_with_provider(Arc::new(provider))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.cert.der().clone()],
                    PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()).into(),
                )
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string().parse().unwrap();
        let server = std::thread::spawn(move || {
            for op in [
                "probe",
                "probe",
                "desktoplogin",
                "dashboard",
                "before",
                "create",
                "after",
                "pre-growth",
                "grow",
                "expanded",
                "publish",
                "logout",
            ] {
                let socket = listener.accept().unwrap().0;
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut stream = BufReader::new(StreamOwned::new(
                    ServerConnection::new(tls.clone()).unwrap(),
                    socket,
                ));
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(stream.read_line(&mut headers).unwrap(), 0);
                }
                let headers = headers.to_ascii_lowercase();
                let mut cookie = "";
                let mut body = "{\"ok\":true}";
                if op == "probe" {
                    assert!(
                        headers.starts_with("head / ")
                            && !headers.contains("cookie:")
                            && !headers.contains("password")
                    );
                    body = "";
                } else {
                    assert!(
                        headers.starts_with("post /api ")
                            && headers.contains("x-tgtdock: 1")
                            && headers.contains(&format!("origin: https://{address}"))
                    );
                    let n = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    let mut payload = vec![0; n];
                    stream.read_exact(&mut payload).unwrap();
                    let payload: Value = serde_json::from_slice(&payload).unwrap();
                    assert_eq!(
                        payload["op"],
                        match op {
                            "before" | "after" | "pre-growth" | "expanded" => "dashboard",
                            "create" | "publish" | "grow" => "change",
                            _ => op,
                        }
                    );
                    if op == "desktoplogin" {
                        assert_eq!(payload["password"], "synthetic password");
                        cookie = "Set-Cookie: __Host-td=0123456789abcdef0123456789abcdef; Secure; Path=/\r\n";
                    } else {
                        assert!(
                            headers.contains("cookie: __host-td=0123456789abcdef0123456789abcdef")
                        );
                    }
                    if matches!(op, "dashboard" | "before") {
                        body = r#"{"ready":true,"portal":"192.0.2.1:3269","disks":[],"locations":[{"id":"pool","free":4294967296,"sparse":true,"read_only":false,"release_only":false}]}"#;
                    }
                    if op == "create" {
                        let action = &payload["request"];
                        assert_eq!(action["action"], "create");
                        assert_eq!(action["client"], "iqn.example:test");
                        assert_eq!(action["secret"].as_str().unwrap().len(), 16);
                        assert!(action.get("overcommit").is_none());
                    }
                    if matches!(op, "after" | "pre-growth") {
                        body = r#"{"ready":true,"portal":"192.0.2.1:3269","disks":[{"id":23,"name":"demo","client":"iqn.example:test","ip":"192.0.2.2","target":"iqn.2026-01.local.tgtdock:1234567890abcdef1234567890abcdef","user":"td23","size":1073741824,"state":"offline"}],"locations":[]}"#;
                    }
                    if op == "grow" {
                        assert_eq!(
                            payload["request"],
                            json!({"action":"grow","id":23,"gib":2,"overcommit":false})
                        );
                    }
                    if op == "expanded" {
                        body = r#"{"ready":true,"portal":"192.0.2.1:3269","disks":[{"id":23,"name":"demo","client":"iqn.example:test","ip":"192.0.2.2","target":"iqn.2026-01.local.tgtdock:1234567890abcdef1234567890abcdef","user":"td23","size":2147483648,"state":"offline"}],"locations":[]}"#;
                    }
                    if op == "publish" {
                        assert_eq!(payload["request"], json!({"action":"publish","id":23}));
                    }
                }
                write!(stream.get_mut(),"HTTP/1.1 200 OK\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                stream.get_mut().flush().unwrap();
            }
        });
        assert!(Api::login(address, "00".repeat(32), "must not send".into()).is_err());
        let api = Api::login(address, pin, "synthetic password".into()).unwrap();
        let dashboard = api.dashboard().unwrap();
        assert_eq!(dashboard.portal.port(), 3269);
        let disk = api
            .create(
                &dashboard,
                "demo",
                "pool",
                1,
                "iqn.example:test",
                "192.0.2.2".parse().unwrap(),
            )
            .unwrap();
        assert!(api.grow(dashboard.portal, &disk, 1).is_err());
        let after = api.grow(dashboard.portal, &disk, 2).unwrap();
        assert_eq!(after.disks[0].size, 2 << 30);
        api.publish(disk.id).unwrap();
        api.logout().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn trusted_pin_requires_all_bytes() {
        assert_eq!(normalize(&["AB"; 32].join(":")).unwrap(), "ab".repeat(32));
        assert!(normalize("12:34").is_err());
        assert!(normalize(&"z".repeat(64)).is_err());
    }
    #[test]
    fn stale_or_ambiguous_selection_never_matches() {
        let mut dashboard: Dashboard = serde_json::from_value(json!({"portal":"192.0.2.1:3260","ready":true,"locations":[],"disks":[
            {"id":3,"name":"test","user":"td3","target":"iqn.2026-01.local.tgtdock:0123456789abcdef0123456789abcdef",
            "client":"iqn.example:test","ip":"192.0.2.5","state":"published","size":1073741824}]})).unwrap();
        let disk = dashboard.disks[0].clone();
        let mut split = disk.clone();
        split.split = Some(Split {
            part_gib: 4,
            locations: vec!["pool".into()],
        });
        for state in ["published", "connected", "review", "unknown"] {
            let mut raw = disk.clone();
            raw.state = state.into();
            assert!(raw.check_growth(2).is_err());
            split.state = state.into();
            assert_eq!(
                split.experimental_growth(),
                matches!(state, "published" | "connected")
            );
            assert!(!raw.experimental_growth());
            assert_eq!(
                split.check_growth(2).is_ok(),
                matches!(state, "published" | "connected")
            );
            assert!(split.check_growth(65537).is_err());
        }
        assert_eq!(disk.serial().unwrap(), "0123456789abcdef");
        assert!(
            dashboard
                .check(dashboard.portal, &disk, "published")
                .is_ok()
        );
        assert!(
            dashboard
                .check(dashboard.portal, &disk, "connected")
                .is_err()
        );
        assert!(
            dashboard
                .check("192.0.2.1:3261".parse().unwrap(), &disk, "published")
                .is_err()
        );
        dashboard.disks.push(disk.clone());
        assert!(
            dashboard
                .check(dashboard.portal, &disk, "published")
                .is_err()
        );
    }
}
