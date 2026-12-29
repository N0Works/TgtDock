use crate::{
    api::{Api, Dashboard, Disk},
    discovery::{self, Candidate},
    initiator::{self, Device},
};
use anyhow::{Context as _, Result};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, Sizable, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use std::net::{Ipv4Addr, SocketAddrV4};

mod disks;
mod forms;
mod style;
use initiator::Step;
use style::*;

const PREFS: &str = r"Software\TgtDock\Client";
fn korean() -> bool {
    use windows_registry::CURRENT_USER;
    if let Ok(lang) = CURRENT_USER
        .open(PREFS)
        .and_then(|k| k.get_string("Language"))
    {
        return lang != "en";
    }
    let setup = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TgtDockClient";
    CURRENT_USER
        .open(setup)
        .and_then(|k| k.get_string("InstallerLanguage"))
        .map_or(true, |v| v != "1033")
}

pub fn run() {
    gpui_platform::application().with_assets(Assets).run(|cx| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Light, None, cx);
        Theme::update(cx, |t| {
            t.colors.primary = rgb(0x006759).into();
            t.colors.primary_hover = rgb(0x005248).into();
            t.colors.primary_active = rgb(0x003f38).into();
            t.colors.ring = rgb(0x006759).into();
            t.tokens.button_primary.background = t.colors.primary.into();
            t.tokens.button_primary_hover.background = t.colors.primary_hover.into();
            t.tokens.button_primary_active.background = t.colors.primary_active.into();
        });
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(790.), px(650.)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("TgtDock Client".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(650.), px(490.))),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Client::new(window, cx));
                let handle = view.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    handle.upgrade().is_none_or(|v| !v.read(cx).busy)
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[derive(Clone)]
struct Server {
    api: Api,
    dashboard: Dashboard,
    pc: Option<(String, Ipv4Addr)>,
}
impl Server {
    fn load(api: Api) -> Result<Self> {
        let dashboard = api.dashboard()?;
        let pc = initiator::local(dashboard.portal).ok();
        Ok(Self { api, dashboard, pc })
    }
}

#[derive(Clone)]
enum Page {
    Inventory,
    Create,
    Selected(Disk, Option<Device>),
    Grow(Disk, Option<Device>, Option<u64>),
    Grown(String, u64, Option<u32>),
}

type Field = Entity<InputState>;
struct Client {
    ko: bool,
    searching: bool,
    candidates: Vec<Candidate>,
    host: Field,
    port: Field,
    pin: Field,
    password: Field,
    chap: Field,
    name: Field,
    gib: Field,
    total: Field,
    ip: Field,
    location: usize,
    boot: bool,
    busy: bool,
    stage: Stage,
    stale: bool,
    expanded: bool,
    created: bool,
    affected: String,
    error: String,
    server: Option<Server>,
    page: Page,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Refresh,
    SignIn,
    SignOut,
    Create,
    Connect,
    Link(Step),
    Inspect,
    Disconnect,
    Grow,
}

impl Stage {
    fn needs_refresh(self, reason: &str) -> bool {
        !matches!(self, Self::SignIn | Self::SignOut)
            && !matches!(
                (self, reason),
                (Self::Connect, "chap") | (Self::Create, "input")
            )
    }
}

impl Client {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |default: &str, placeholder: &str, masked| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(default.to_owned())
                    .placeholder(placeholder.to_owned())
                    .masked(masked)
            })
        };
        let mut client = Self {
            ko: korean(),
            searching: false,
            candidates: vec![],
            host: field("", "192.168.0.100", false),
            port: field(&discovery::DEFAULT_PORT.to_string(), "", false),
            pin: field("", "SHA-256", false),
            password: field("", "", true),
            chap: field("", "", true),
            name: field("", "Games", false),
            gib: field("100", "", false),
            total: field("", "GiB", false),
            ip: field("", "", false),
            location: 0,
            boot: false,
            busy: false,
            stage: Stage::Refresh,
            stale: false,
            expanded: false,
            created: false,
            affected: String::new(),
            error: String::new(),
            server: None,
            page: Page::Inventory,
        };
        for field in [&client.host, &client.port, &client.password, &client.pin] {
            cx.subscribe_in(field, window, |s, _, event: &InputEvent, w, cx| {
                if s.busy || s.server.is_some() {
                    return;
                }
                match event {
                    InputEvent::PressEnter { .. } => s.sign_in(w, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            })
            .detach();
        }
        client.search(cx);
        client
    }
    fn t(&self, ko: &'static str, en: &'static str) -> &'static str {
        if self.ko { ko } else { en }
    }

    fn progress(&self) -> &'static str {
        use Stage::*;
        match self.stage {
            SignIn => self.t("로그인", "Sign in"),
            SignOut => self.t("로그아웃", "Sign out"),
            Refresh => self.t("목록 새로 고침", "Refresh disks"),
            Create => self.t("디스크 생성", "Create disk"),
            Connect => self.t("연결 준비", "Prepare connection"),
            Link(Step::Created) => self.t("연결 준비", "Prepare connection"),
            Link(Step::Publish) => self.t("서버 게시", "Publish target"),
            Link(Step::Discover) => self.t("Windows 대상 검색", "Discover target in Windows"),
            Link(Step::Login) => self.t("iSCSI 연결", "Connect via iSCSI"),
            Link(Step::Verify) => self.t("연결 후 장치 확인", "Verify connected device"),
            Link(Step::Register) => self.t("자동 연결 등록", "Register startup connection"),
            Inspect => self.t("Windows 디스크 확인", "Check Windows disk"),
            Disconnect => self.t("세션 연결 해제", "Disconnect session"),
            Grow => self.t("디스크 확장", "Expand disk"),
        }
    }
    fn message(&self) -> &'static str {
        match self.error.as_str() {
            "address" if self.server.is_some() => self.t(
                "이 PC의 네트워크 경로를 확인하세요.",
                "Check the network route from this PC.",
            ),
            "address" => self.t(
                "서버 IPv4 주소와 관리 포트(1024~65535)를 확인하세요.",
                "Check the server IPv4 address and port (1024–65535).",
            ),
            "pin" => self.t(
                "처음 연결할 때는 서버 로그의 인증서 지문이 필요합니다.",
                "Enter the fingerprint from the trusted server log for first use.",
            ),
            "pin_format" => self.t(
                "SHA-256 지문 64자리를 모두 붙여 넣으세요.",
                "Paste the full 64 hexadecimal digits of the SHA-256 fingerprint.",
            ),
            "mismatch" => self.t(
                "인증서 지문이 다릅니다. 서버 관리자에게 변경 여부를 확인하세요.",
                "Certificate mismatch. Verify the change with your administrator.",
            ),
            "login" => self.t(
                "관리자 비밀번호가 맞지 않습니다.",
                "The administrator password was rejected.",
            ),
            "limited" => self.t(
                "로그인 요청이 너무 잦습니다. 2초 후 다시 시도하세요.",
                "Too many sign-in attempts. Try again in two seconds.",
            ),
            "forbidden" => self.t(
                "서버가 접근을 거부했습니다. 웹 초기 설정과 관리 주소를 확인하세요.",
                "Access denied. Check web setup and the management address.",
            ),
            "expired" => self.t(
                "관리 세션이 만료됐습니다. 다시 로그인하세요.",
                "The management session expired. Sign in again.",
            ),
            "version" => self.t(
                "클라이언트 로그인을 지원하는 서버 버전으로 업데이트하세요.",
                "Update the server to a version that supports desktop sign-in.",
            ),
            "network" => self.t(
                "서버 응답을 확인할 수 없습니다. 주소와 HTTPS 연결을 확인하세요.",
                "No verified server response. Check the address and HTTPS connection.",
            ),
            "vault" => self.t(
                "Windows 자격 증명 관리자에 접근하지 못했습니다.",
                "Windows Credential Manager is unavailable.",
            ),
            "name" => self.t(
                "이름은 영문, 숫자, - 또는 _로 1~48자까지 입력하세요.",
                "Use 1–48 letters (A–Z), digits, hyphens or underscores.",
            ),
            "duplicate" => self.t(
                "같은 이름의 디스크가 있습니다. 다른 이름을 입력하세요.",
                "This disk name is taken. Choose a different name.",
            ),
            "size" => self.t(
                "용량은 1~65,536 GiB 사이의 정수로 입력하세요.",
                "Enter a whole number from 1 to 65,536 GiB.",
            ),
            "ip" => self.t(
                "서버에서 보이는 이 PC의 IPv4 주소를 입력하세요.",
                "Enter this PC’s IPv4 address as seen by the server.",
            ),
            "chap" => self.t(
                "디스크의 CHAP 비밀번호를 입력하세요. 영문과 숫자로 12~16자입니다.",
                "Enter this disk’s CHAP password (12–16 letters or digits).",
            ),
            "service" => self.t(
                "Windows iSCSI 초기자(iscsicpl)에서 서비스 상태와 권한을 확인하세요.",
                "Check the Microsoft iSCSI service and permissions in iscsicpl.",
            ),
            "connect" => self.t(
                "서버 게시 상태와 이 PC의 접근 권한, CHAP 비밀번호를 확인하세요.",
                "Check publication, PC access and CHAP credentials.",
            ),
            "busy" => self.t(
                "사용 중인 디스크입니다. 디스크 관리에서 오프라인 상태를 확인하세요.",
                "Disk in use. Verify it is offline in Disk Management.",
            ),
            "identity" => self.t(
                "대상 또는 상태가 바뀌었습니다. 서버와 이 PC의 정보를 확인하세요.",
                "Target or state changed. Check server and PC details.",
            ),
            "partial" => self.t(
                "결과가 불확실합니다. 다시 실행하기 전에 서버와 Windows 상태를 확인하세요.",
                "Result uncertain. Check the server and Windows before retrying.",
            ),
            _ => self.t(
                "요청 결과를 확인할 수 없습니다. 웹에서 현재 상태를 확인하세요.",
                "Request not confirmed. Check the web dashboard before retrying.",
            ),
        }
    }
    fn field(&self, label: &'static str, value: &Field) -> Div {
        column()
            .gap_1()
            .flex_1()
            .min_w_0()
            .child(strong(label).text_sm())
            .child(Input::new(value).aria_label(label).disabled(self.busy))
    }
    fn button(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        Button::new(id)
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, w, cx| {
                if !s.busy {
                    action(s, w, cx);
                    cx.notify();
                }
            }))
    }
    fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        self.chap.update(cx, |v, cx| v.set_value("", w, cx));
        self.page = page;
        self.expanded = false;
        self.boot = false;
        self.error.clear();
    }

    fn work(
        &mut self,
        cx: &mut Context<Self>,
        stage: Stage,
        job: impl FnOnce(&dyn Fn(Step)) -> Result<(Option<Server>, Page)> + Send + 'static,
    ) {
        self.busy = true;
        self.error.clear();
        self.stage = stage;
        if stage != Stage::Refresh || !self.stale {
            self.created = false;
            self.affected = match &self.page {
                Page::Selected(d, _) | Page::Grow(d, ..) => d.name.clone(),
                Page::Create => self.name.read(cx).value().trim().to_string(),
                _ => String::new(),
            };
        }
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let task = cx.background_executor().spawn(async move {
            job(&|step| {
                let _ = tx.try_send(step);
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(step) = rx.recv().await {
                let _ = this.update(cx, |s, cx| {
                    if step == Step::Created {
                        s.created = true;
                    }
                    s.stage = Stage::Link(step);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = this.update(cx, move |s, cx| {
                s.busy = false;
                match result {
                    Ok((server, page)) => {
                        s.server = server;
                        s.page = page;
                        s.boot = false;
                        s.expanded = false;
                        s.stale = false;
                        s.created = false;
                    }
                    Err(err) => {
                        s.error = err.to_string();
                        if s.error == "expired" || stage == Stage::SignOut {
                            s.server = None;
                            s.page = Page::Inventory;
                            s.stale = false;
                        } else if s.server.is_some() && s.stage.needs_refresh(&s.error) {
                            s.stale = true;
                            s.page = Page::Inventory;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn sign_in(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let address = format!(
            "{}:{}",
            self.host.read(cx).value().trim(),
            self.port.read(cx).value().trim()
        );
        let pin = self.pin.read(cx).value().to_string();
        let password = self.password.read(cx).value().to_string();
        self.password.update(cx, |v, cx| v.set_value("", w, cx));
        self.work(cx, Stage::SignIn, move |_| {
            let api = Api::login(
                address.parse::<SocketAddrV4>().context("address")?,
                pin,
                password,
            )?;
            Ok((Some(Server::load(api)?), Page::Inventory))
        });
    }
    fn search(&mut self, cx: &mut Context<Self>) {
        if self.searching {
            return;
        }
        self.searching = true;
        let task = cx
            .background_executor()
            .spawn(async { discovery::search() });
        cx.spawn(async move |this, cx| {
            let candidates = task.await;
            let _ = this.update(cx, |s, cx| {
                s.candidates = candidates;
                s.searching = false;
                cx.notify();
            });
        })
        .detach();
    }
    fn select_server(
        &mut self,
        address: SocketAddrV4,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = address.ip().to_string();
        let port = address.port().to_string();
        if self.busy
            || self.server.is_some()
            || self.searching
            || (self.host.read(cx).value().as_ref() == host
                && self.port.read(cx).value().as_ref() == port)
        {
            return;
        }
        self.password
            .update(cx, |v, cx| v.set_value("", window, cx));
        self.pin.update(cx, |v, cx| v.set_value("", window, cx));
        self.host.update(cx, |v, cx| v.set_value(host, window, cx));
        self.port.update(cx, |v, cx| v.set_value(port, window, cx));
        self.error.clear();
        cx.notify();
    }
    fn boot_option(&self, cx: &Context<Self>) -> Checkbox {
        Checkbox::new("boot")
            .checked(self.boot)
            .disabled(self.busy)
            .label(self.t(
                "Windows 시작 시 자동 연결 등록",
                "Register for reconnection at Windows startup",
            ))
            .on_click(cx.listener(|s, checked: &bool, _, cx| {
                s.boot = *checked;
                cx.notify();
            }))
    }

    fn top(&self, cx: &Context<Self>) -> Div {
        let mut bar = row()
            .h(px(58.))
            .px_5()
            .flex_shrink_0()
            .bg(rgb(WHITE))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .size(px(32.))
                    .justify_center()
                    .bg(rgb(TEAL))
                    .rounded_lg()
                    .child(glyph(SERVER, 22., WHITE)),
            )
            .child(strong("TgtDock").text_size(px(19.)));
        if let Some(server) = &self.server {
            bar = bar
                .child(div().h(px(18.)).w(px(1.)).bg(rgb(LINE)))
                .child(hint(format!("iSCSI   {}", server.dashboard.portal)));
        }
        bar = bar.child(spaced()).child(
            self.button("language", self.t("English", "한국어"), cx, |s, _, _| {
                s.ko = !s.ko;
                let _ = windows_registry::CURRENT_USER
                    .create(PREFS)
                    .and_then(|k| k.set_string("Language", s.t("ko", "en")));
            })
            .ghost(),
        );
        if self.server.is_some() {
            bar = bar.child(
                self.button(
                    "logout",
                    self.t("로그아웃", "Sign out"),
                    cx,
                    |s, w, cx| {
                        let api = s.server.as_ref().unwrap().api.clone();
                        s.navigate(Page::Inventory, w, cx);
                        s.work(cx, Stage::SignOut, move |_| {
                            api.logout()?;
                            Ok((None, Page::Inventory))
                        });
                    },
                )
                .small(),
            );
        }
        bar
    }
    fn screen(&self, server: &Server, compact: bool, cx: &Context<Self>) -> Div {
        let mut body = column()
            .size_full()
            .max_w(px(1100.))
            .p_5()
            .gap_3()
            .when(compact, |v| v.p_3().gap_2());
        if !matches!(self.page, Page::Inventory) {
            let title = match self.page {
                Page::Create => self.t("새 디스크", "New disk"),
                Page::Selected(..) => self.t("디스크 상세", "Disk details"),
                _ => self.t("디스크 확장", "Expand disk"),
            };
            body = body.child(
                row()
                    .flex_shrink_0()
                    .child(
                        self.button(
                            "back",
                            self.t("‹  디스크 목록", "‹  All disks"),
                            cx,
                            |s, w, cx| s.navigate(Page::Inventory, w, cx),
                        )
                        .small(),
                    )
                    .child(hint("/"))
                    .child(strong(title).text_size(px(17.))),
            );
        }
        if self.busy {
            let text = if self.stale {
                self.t("목록 새로 고침", "Refresh disks")
            } else {
                self.progress()
            };
            let status = if self.created && !self.stale {
                format!(
                    "{} · {}  —  {text}…",
                    self.affected,
                    self.t("생성 완료", "Created")
                )
            } else {
                format!("{text}…")
            };
            body = body.child(notice(status, false));
        } else if !self.error.is_empty() && self.error != "growth" {
            let text = if self.stale {
                let target = if self.affected.is_empty() {
                    String::new()
                } else {
                    format!("{}  ·  ", self.affected)
                };
                let created = if self.created {
                    self.t("생성 완료 · ", "Created · ")
                } else {
                    ""
                };
                format!(
                    "{target}{created}{}  —  {} {}",
                    self.progress(),
                    self.message(),
                    self.t(
                        "아래는 이전 목록입니다. 새로 고치세요.",
                        "List out of date. Refresh to continue."
                    )
                )
            } else {
                self.message().into()
            };
            body = body.child(notice(text, true));
        }
        body.child(match &self.page {
            Page::Inventory => self.inventory(server, compact, cx),
            Page::Create => self.create(server, cx),
            Page::Selected(d, v) => self.details(server, d, v.as_ref(), cx),
            Page::Grow(d, device, total) => self.grow(d, device, *total, cx),
            Page::Grown(name, gib, number) => self.grown(name, *gib, *number, cx),
        })
    }
}

fn open(
    server: Server,
    disk: Disk,
    entered: String,
    boot: bool,
    progress: &dyn Fn(Step),
) -> Result<(Option<Server>, Page)> {
    let portal = server.dashboard.portal;
    let device = initiator::connect(&server.api, portal, &disk, entered, boot, progress)?;
    let server = Server::load(server.api)?;
    server.dashboard.check(portal, &disk, "connected")?;
    Ok((
        Some(server),
        Page::Selected(
            Disk {
                state: "connected".into(),
                ..disk
            },
            Some(device),
        ),
    ))
}

impl Render for Client {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(730.) || w.viewport_size().height < px(580.);
        let content = match &self.server {
            Some(server) => self.screen(server, compact, cx),
            None => self.login(compact, cx),
        };
        column()
            .size_full()
            .gap_0()
            .text_size(px(15.))
            .text_color(rgb(INK))
            .bg(rgb(BG))
            .child(self.top(cx))
            .child(column().min_h_0().flex_1().items_center().child(content))
    }
}

#[cfg(test)]
mod tests {
    use super::{Stage, Step};
    #[test]
    fn uncertain_outcomes_require_a_fresh_inventory() {
        for reason in ["service", "identity", "chap", "network", "vault"] {
            assert!(Stage::Link(Step::Created).needs_refresh(reason));
        }
        for stage in [
            Stage::Create,
            Stage::Grow,
            Stage::Disconnect,
            Stage::Link(Step::Login),
            Stage::Link(Step::Verify),
        ] {
            assert!(stage.needs_refresh("partial"));
            assert!(stage.needs_refresh("network"));
        }
        assert!(!Stage::Connect.needs_refresh("chap"));
        assert!(!Stage::SignIn.needs_refresh("login"));
    }
}
