use crate::{
    api::{Api, Dashboard, Disk},
    discovery::{self, Candidate},
    initiator::{self, Device},
};
use anyhow::{Context as _, Result};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};
use std::net::{Ipv4Addr, SocketAddrV4};

pub fn run() {
    gpui_platform::application().run(|cx| {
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
    Grow(Disk, Option<String>, Option<u64>),
    Grown(String, u64),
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
    error: String,
    server: Option<Server>,
    page: Page,
}

fn column() -> Div {
    div().flex().flex_col().gap_2()
}
fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn hint(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(0x4d626a)).child(text.into())
}
fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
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
            ko: true,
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
            error: String::new(),
            server: None,
            page: Page::Inventory,
        };
        client.search(cx);
        client
    }
    fn t(&self, ko: &'static str, en: &'static str) -> &'static str {
        if self.ko { ko } else { en }
    }
    fn message(&self) -> &'static str {
        match self.error.as_str() {
            "pin" => self.t("컨테이너 로그의 인증서 지문을 확인해 입력하세요. 기존 지문과 다르면 관리자에게 확인하세요.","Check the SHA-256 fingerprint in trusted container logs. Investigate unexpected changes."),
            "growth" => self.t("현재보다 큰 전체 용량을 65,536 GiB 이하로 입력하세요.", "Enter a larger total size, up to 65,536 GiB."),
            "address" => self.t("서버 IPv4 주소와 관리 포트를 확인하세요.","Check the server IPv4 address and management port."),
            "input" => self.t("이름(영문·숫자·-·_), 용량과 PC의 IPv4 주소를 확인하세요.","Check the name (letters, digits, - or _), size and PC IPv4 address."),
            "login" => self.t("웹에서 초기 설정을 마치고 관리자 비밀번호를 확인하세요. 2초 후 다시 시도하세요.","Complete setup on the web, check the password and wait two seconds before retrying."),
            "expired" => self.t("세션이 만료됐습니다. 다시 로그인하세요.","Session expired. Sign in again."),
            "version" => self.t("이 서버 버전은 클라이언트 로그인을 지원하지 않습니다.","This server does not support desktop login."),
            "network" => self.t("서버 응답을 확인할 수 없습니다. 주소와 인증서를 확인하고 작업 상태를 새로 고치세요.","No verified response. Check the address and certificate, then refresh before retrying."),
            "vault" => self.t("Windows 자격 증명 관리자에 접근하지 못했습니다. 디스크 상태를 확인하세요.","Cannot access Windows Credential Manager. Check disk state."),
            "chap" => self.t("이 디스크의 CHAP 비밀번호를 입력하세요. 영문과 숫자 12~16자를 사용합니다.","Enter this disk’s CHAP password (12–16 letters or digits)."),
            "service" => self.t("Windows에서 iscsicpl을 열어 서비스를 확인하세요. 연결 작업에는 관리자 권한이 필요합니다.","Check the service in iscsicpl. Run as administrator for connection operations."),
            "connect" => self.t("연결하지 못했습니다. 게시 상태와 이 PC의 접근 권한, CHAP 비밀번호를 확인하세요.","Login failed. Check publication, PC access and CHAP credentials."),
            "busy" => self.t("사용 중인 디스크는 해제할 수 없습니다. 디스크 관리에서 상태를 확인하세요.","Cannot release an active disk. Check Disk Management."),
            "identity" => self.t("대상이나 상태가 일치하지 않습니다. 포털과 PC 정보를 확인하고 새로 고치세요.","Cannot verify one matching device. Check the portal and PC, then refresh."),
            "partial" => self.t("작업 결과를 확인할 수 없습니다. 다시 실행하지 말고 양쪽 연결 상태를 확인하세요.","Result uncertain. Check both ends before any further action."),
            _ => self.t("요청을 완료하지 못했습니다. 다시 시도하기 전에 웹에서 현재 상태를 확인하세요.","Request not confirmed. Check current state in the dashboard before retrying."),
        }
    }
    fn field(&self, label: &'static str, value: &Field) -> Div {
        column()
            .flex_1()
            .min_w_0()
            .child(hint(label))
            .child(Input::new(value).disabled(self.busy))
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
        self.boot = false;
        self.error.clear();
    }
    fn work(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<(Option<Server>, Page)> + Send + 'static,
    ) {
        self.busy = true;
        self.error.clear();
        let task = cx.background_executor().spawn(async move { job() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |s, cx| {
                s.busy = false;
                match result {
                    Ok((server, page)) => {
                        s.server = server;
                        s.page = page;
                        s.boot = false;
                    }
                    Err(err) => {
                        s.error = err.to_string();
                        if s.error == "expired" {
                            s.server = None;
                            s.page = Page::Inventory;
                        }
                        if !matches!(
                            s.error.as_str(),
                            "chap" | "input" | "address" | "pin" | "login"
                        ) {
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
        self.work(cx, move || {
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
    fn servers(&self, cx: &Context<Self>) -> Div {
        let mut bar = row().justify_between();
        if self.searching {
            bar = bar.child(hint(self.t("서버 찾는 중…", "Looking for servers…")));
        } else if self.candidates.is_empty() {
            bar = bar.child(hint(self.t("검색된 서버가 없습니다.", "No servers found.")));
        } else {
            let this = cx.entity().downgrade();
            let candidates = self.candidates.clone();
            let portal = self.t("등록된 포털", "Registered portal");
            bar = bar.child(
                Button::new("servers")
                    .label(format!(
                        "{} ({}) ▾",
                        self.t("서버 선택", "Select server"),
                        candidates.len()
                    ))
                    .disabled(self.busy)
                    .dropdown_menu(move |mut menu, _, _| {
                        for &candidate in &candidates {
                            let this = this.clone();
                            let address = candidate.address;
                            let source = if candidate.advertised {
                                "TgtDock"
                            } else {
                                portal
                            };
                            menu = menu.item(
                                PopupMenuItem::new(format!("{source} · {address}")).on_click(
                                    move |_, window, cx| {
                                        let _ = this.update(cx, |s, cx| {
                                            s.select_server(address, window, cx);
                                        });
                                    },
                                ),
                            );
                        }
                        menu
                    }),
            );
        }
        bar.child(
            self.button(
                "search",
                self.t("다시 찾기", "Search again"),
                cx,
                |s, _, cx| s.search(cx),
            )
            .disabled(self.busy || self.searching),
        )
    }
    fn login(&self, cx: &Context<Self>) -> Div {
        column().w_full().max_w(px(475.)).gap_5().child(heading(self.t("서버 로그인","Sign in to server")))
            .child(self.servers(cx))
            .child(row().child(self.field(self.t("서버 IPv4 주소","Server IPv4"),&self.host).flex_basis(px(200.)))
                .child(self.field(self.t("관리 포트","Web port"),&self.port)))
            .child(self.field(self.t("관리자 비밀번호","Administrator password"),&self.password))
            .child(column().child(self.field(self.t("인증서 지문","Certificate fingerprint"),&self.pin))
                .child(hint(self.t("첫 로그인 시 컨테이너 로그의 WebUI certificate SHA-256 값을 입력하세요.","On first login, paste WebUI certificate SHA-256 from the trusted container log."))))
            .child(self.button("login",self.t("로그인","Sign in"),cx,Self::sign_in).primary().w_full())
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
    fn inventory(&self, server: &Server, cx: &Context<Self>) -> Div {
        let data = &server.dashboard;
        let ready = data.ready && server.pc.is_some();
        let mut list = column().w_full().gap_4().child(
            row()
                .justify_between()
                .child(heading(self.t("디스크", "Disks")))
                .child(
                    row()
                        .child(self.button(
                            "reload",
                            self.t("새로 고침", "Refresh"),
                            cx,
                            |s, _, cx| {
                                let api = s.server.as_ref().unwrap().api.clone();
                                s.work(cx, move || Ok((Some(Server::load(api)?), Page::Inventory)));
                            },
                        ))
                        .child(
                            self.button(
                                "create",
                                self.t("새 디스크", "New disk"),
                                cx,
                                |s, w, cx| {
                                    let server = s.server.as_ref().unwrap();
                                    let ip = server.pc.as_ref().unwrap().1.to_string();
                                    s.location = server
                                        .dashboard
                                        .locations
                                        .iter()
                                        .position(|l| l.usable())
                                        .unwrap_or(0);
                                    s.ip.update(cx, |v, cx| v.set_value(ip, w, cx));
                                    s.name.update(cx, |v, cx| v.set_value("", w, cx));
                                    s.navigate(Page::Create, w, cx);
                                },
                            )
                            .primary()
                            .disabled(
                                self.busy || !ready || !data.locations.iter().any(|l| l.usable()),
                            ),
                        ),
                ),
        );
        list = list.child(hint(format!("iSCSI   {}", data.portal)));
        if !data.ready {
            list = list.child(hint(self.t(
                "서버 연결 상태를 확인할 수 없습니다.",
                "Server state unavailable.",
            )));
        }
        if server.pc.is_none() {
            list = list.child(hint(self.t(
                "iscsicpl에서 Microsoft iSCSI 서비스를 확인한 뒤 새로 고치세요.",
                "Check the Microsoft iSCSI service in iscsicpl, then refresh.",
            )));
        }
        if data.disks.is_empty() {
            list = list.child(hint(self.t("아직 디스크가 없습니다.", "No disks yet.")));
        }
        for (index, d) in data.disks.iter().enumerate() {
            let mine = server.pc.as_ref().is_some_and(|(id, _)| *id == d.client);
            let state = match d.state.as_str() {
                "connected" => self.t("서버 세션 있음", "Server session active"),
                "published" => self.t("연결 대기", "Waiting for login"),
                "offline" => self.t("게시 안 됨", "Unpublished"),
                _ => self.t("확인 필요", "Review required"),
            };
            let disk = d.clone();
            let enabled = ready
                && mine
                && matches!(disk.state.as_str(), "offline" | "published" | "connected");
            list = list.child(
                row()
                    .border_t_1()
                    .border_color(rgb(0xced9da))
                    .pt_4()
                    .child(column().flex_1().child(d.name.clone()).child(hint(format!(
                        "{} GiB   /   {}",
                        d.size >> 30,
                        d.ip
                    ))))
                    .child(hint(state))
                    .child(
                        self.button(
                            ("disk", index),
                            if mine {
                                self.t("자세히", "Details")
                            } else {
                                self.t("다른 PC", "Other PC")
                            },
                            cx,
                            move |s, w, cx| s.navigate(Page::Selected(disk.clone(), None), w, cx),
                        )
                        .disabled(self.busy || !enabled),
                    ),
            );
        }
        list
    }
    fn create(&self, server: &Server, cx: &Context<Self>) -> Div {
        let loc = &server.dashboard.locations[self.location];
        let pc = server.pc.as_ref().unwrap();
        let mut form = column()
            .w_full()
            .gap_4()
            .child(heading(self.t("새 디스크", "New disk")))
            .child(
                row()
                    .child(self.field(self.t("이름", "Name"), &self.name))
                    .child(self.field(self.t("용량 (GiB)", "Size (GiB)"), &self.gib)),
            )
            .child(hint(self.t("저장소", "Storage")));
        for (i, l) in server
            .dashboard
            .locations
            .iter()
            .enumerate()
            .filter(|(_, l)| l.usable())
        {
            let btn = self.button(
                ("location", i),
                if i == self.location {
                    self.t("선택됨", "Selected")
                } else {
                    self.t("선택", "Select")
                },
                cx,
                move |s, _, _| s.location = i,
            );
            form = form.child(
                row()
                    .child(if i == self.location {
                        btn.primary()
                    } else {
                        btn
                    })
                    .child(l.id.clone())
                    .child(hint(format!(
                        "{} GiB {}",
                        l.free.unwrap_or(0) >> 30,
                        self.t("남음", "free")
                    ))),
            );
        }
        let location = loc.id.clone();
        form.child(hint(pc.0.clone())).child(self.field(self.t("서버에서 보이는 이 PC의 IPv4 주소","PC IPv4 as seen by the server"),&self.ip))
            .child(hint(self.t("CHAP 비밀번호는 Windows 자격 증명 관리자에 저장합니다. 디스크는 포맷하지 않습니다.","CHAP is saved in Windows Credential Manager. The disk will not be formatted.")))
            .child(self.boot_option(cx))
            .child(self.button("do-create",self.t("만들고 연결","Create and connect"),cx,move|s,_,cx| {
                let name=s.name.read(cx).value().trim().to_string();
                let gib=s.gib.read(cx).value().to_string();
                let ip=s.ip.read(cx).value().to_string();
                let location=location.clone();
                let server=s.server.as_ref().unwrap().clone();
                let boot=s.boot;
                s.work(cx,move|| {
                    let (iqn,_)=initiator::local(server.dashboard.portal)?;
                    anyhow::ensure!(server.pc.as_ref().is_some_and(|pc|pc.0==iqn),"identity");
                    let disk=server.api.create(&server.dashboard,&name,&location,gib.parse().context("input")?,&iqn,ip.parse().context("input")?)?;
                    open(server,disk,String::new(),boot)
                });
            }).primary())
    }
    fn grow(
        &self,
        disk: &Disk,
        session: &Option<String>,
        total: Option<u64>,
        cx: &Context<Self>,
    ) -> Div {
        let current = disk.size >> 30;
        let mut form = column()
            .w_full()
            .gap_4()
            .child(heading(self.t("디스크 확장", "Expand disk")))
            .child(format!("{}   /   {current} GiB", disk.name))
            .child(hint(disk.target.clone()));
        if disk.state == "connected" {
            form = form.child(hint(self.t("연결 중인 분할 디스크 확장은 시험 기능입니다. 연결을 끊지 않고 서버에 조각을 추가합니다.", "Online expansion is experimental. The server appends parts without disconnecting this session.")));
        }
        let disk = disk.clone();
        let session = session.clone();
        if let Some(gib) = total {
            return form.child(heading(format!("{current} GiB → {gib} GiB")))
                .child(hint(self.t("서버 디스크만 확장합니다. 용량을 다시 줄일 수 없습니다. Windows 볼륨은 그대로 유지됩니다.","This grows only the server disk. It cannot be shrunk. The Windows volume will not change.")))
                .child(self.button("confirm-grow",self.t("확장 실행", "Confirm expansion"),cx,move|s,_,cx| {
                    let mut server = s.server.as_ref().unwrap().clone();
                    let d = disk.clone();
                    let session = session.clone();
                    s.work(cx,move|| {
                        let portal = server.dashboard.portal;
                        anyhow::ensure!(initiator::local(portal)?.0 == d.client, "identity");
                        if d.state == "connected" {
                            let live = initiator::inspect(portal,&d)?;
                            anyhow::ensure!(Some(live.session) == session, "identity");
                        }
                        server.dashboard = server.api.grow(portal,&d,gib)?;
                        Ok((Some(server),Page::Grown(d.name,gib)))
                    });
                }).primary());
        }
        form.child(self.field(
            self.t("확장 후 전체 용량 (GiB)", "New total capacity (GiB)"),
            &self.total,
        ))
        .child(
            self.button(
                "review-grow",
                self.t("변경 내용 확인", "Review changes"),
                cx,
                move |s, w, cx| {
                    let gib = s.total.read(cx).value().trim().parse().unwrap_or(0);
                    if disk.check_growth(gib).is_err() {
                        s.error = "growth".into();
                        return;
                    }
                    s.navigate(Page::Grow(disk.clone(), session.clone(), Some(gib)), w, cx);
                },
            )
            .primary(),
        )
    }
    fn details(
        &self,
        server: &Server,
        disk: &Disk,
        device: Option<&Device>,
        cx: &Context<Self>,
    ) -> Div {
        let mut panel = column()
            .w_full()
            .gap_4()
            .child(heading(disk.name.clone()))
            .child(hint(format!(
                "{} GiB   /   {}   /   LUN 1",
                disk.size >> 30,
                server.dashboard.portal
            )))
            .child(hint(disk.target.clone()))
            .child(hint(format!("{}   /   {}", disk.client, disk.ip)));
        if disk.can_grow() && (disk.state != "connected" || device.is_some()) {
            let d = disk.clone();
            let session = device.map(|v| v.session.clone());
            panel = panel.child(self.button(
                "grow",
                self.t("디스크 확장", "Expand disk"),
                cx,
                move |s, w, cx| {
                    s.total.update(cx, |v, cx| v.set_value("", w, cx));
                    s.navigate(Page::Grow(d.clone(), session.clone(), None), w, cx);
                },
            ));
        } else if disk.split.is_none() && disk.state != "offline" {
            panel = panel.child(hint(self.t(
                "단일 RAW 디스크는 연결을 끊고 대시보드에서 게시를 해제한 뒤 확장할 수 있습니다.",
                "To expand a RAW disk, disconnect it and unpublish it in the dashboard first.",
            )));
        }
        if disk.state != "connected" {
            let d = disk.clone();
            let title = if d.state == "offline" {
                self.t("게시하고 연결", "Publish and connect")
            } else {
                self.t("연결", "Connect")
            };
            return panel
                .child(self.field(
                    self.t(
                        "CHAP 비밀번호 · 저장된 값이 있으면 비워 두세요",
                        "CHAP password · leave blank to use saved credentials",
                    ),
                    &self.chap,
                ))
                .child(self.boot_option(cx))
                .child(
                    self.button("connect", title, cx, move |s, w, cx| {
                        let entered = s.chap.read(cx).value().to_string();
                        s.chap.update(cx, |v, cx| v.set_value("", w, cx));
                        let server = s.server.as_ref().unwrap().clone();
                        let boot = s.boot;
                        let d = d.clone();
                        s.work(cx, move || open(server, d, entered, boot));
                    })
                    .primary(),
                );
        }
        let d = disk.clone();
        panel = panel
            .child(hint(self.t(
                "서버에 연결된 세션이 있습니다. Windows 디스크 상태는 별도로 확인하세요.",
                "A session exists on the server. Verify the Windows device separately.",
            )))
            .child(self.button(
                "verify",
                self.t("Windows 디스크 확인", "Check Windows disk"),
                cx,
                move |s, _, cx| {
                    let server = s.server.as_ref().unwrap().clone();
                    let d = d.clone();
                    s.work(cx, move || {
                        let updated = Server::load(server.api)?;
                        updated
                            .dashboard
                            .check(server.dashboard.portal, &d, "connected")?;
                        let device = initiator::inspect(updated.dashboard.portal, &d)?;
                        Ok((Some(updated), Page::Selected(d, Some(device))))
                    });
                },
            ));
        if let Some(device) = device {
            let state = if device.offline {
                self.t("오프라인", "Offline")
            } else {
                self.t("온라인", "Online")
            };
            panel=panel.child(heading(format!("{} {} · {}",self.t("디스크","Disk"),device.number,state)))
                .child(hint(self.t("Win + R → diskmgmt.msc에서 번호와 용량을 확인하세요. 기존 디스크는 초기화하지 마세요. 해제하려면 먼저 파일을 닫고 해당 디스크만 오프라인으로 전환하세요.","Check number and size in Win + R → diskmgmt.msc. Never initialize an existing disk. To disconnect, close files and take only this disk offline first.")));
            if device.persistent {
                panel = panel.child(hint(self.t(
                    "부팅 시 자동 연결은 해제 후에도 유지됩니다.",
                    "Startup registration remains after disconnect.",
                )));
            }
            let d = disk.clone();
            let device = device.clone();
            let offline = device.offline;
            panel = panel.child(
                self.button(
                    "release",
                    self.t("이 세션 연결 해제", "Disconnect this session"),
                    cx,
                    move |s, _, cx| {
                        let server = s.server.as_ref().unwrap().clone();
                        let d = d.clone();
                        let device = device.clone();
                        s.work(cx, move || {
                            initiator::release(&server.api, server.dashboard.portal, &d, &device)?;
                            Ok((Some(Server::load(server.api)?), Page::Inventory))
                        });
                    },
                )
                .disabled(self.busy || !offline),
            );
        }
        panel
    }
}

fn open(server: Server, disk: Disk, entered: String, boot: bool) -> Result<(Option<Server>, Page)> {
    let portal = server.dashboard.portal;
    let device = initiator::connect(&server.api, portal, &disk, entered, boot)?;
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = row()
            .px_6()
            .py_4()
            .bg(rgb(0xffffff))
            .border_b_1()
            .border_color(rgb(0xced9da))
            .child(heading("TgtDock"))
            .child(div().flex_1())
            .child(
                self.button("language", self.t("English", "한국어"), cx, |s, _, _| {
                    s.ko = !s.ko
                }),
            );
        let content = if let Some(server) = &self.server {
            bar = bar.child(self.button(
                "logout",
                self.t("로그아웃", "Sign out"),
                cx,
                |s, w, cx| {
                    let server = s.server.take().unwrap();
                    s.navigate(Page::Inventory, w, cx);
                    s.work(cx, move || {
                        server.api.logout()?;
                        Ok((None, Page::Inventory))
                    });
                },
            ));
            let mut page = column().gap_4().w_full();
            if !matches!(self.page, Page::Inventory) {
                page = page.child(row().child(self.button(
                    "back",
                    self.t("디스크 목록", "All disks"),
                    cx,
                    |s, w, cx| s.navigate(Page::Inventory, w, cx),
                )));
            }
            page.child(match &self.page {
                Page::Inventory => self.inventory(server, cx),
                Page::Create => self.create(server, cx),
                Page::Selected(d, v) => self.details(server, d, v.as_ref(), cx),
                Page::Grow(d, session, total) => self.grow(d,session,*total,cx),
                Page::Grown(name, gib) => column().gap_4()
                    .child(heading(self.t("서버 디스크를 확장했습니다", "Server disk expanded")))
                    .child(format!("{name}   /   {gib} GiB"))
                    .child(hint(self.t("Windows 볼륨은 변경하지 않았습니다. 디스크 관리에서 디스크 번호와 새 용량을 확인하세요. 새 용량이 보이지 않으면 동작 → 디스크 다시 검색을 선택하세요.","The Windows volume is unchanged. Verify the disk number and new size in Disk Management. If necessary, choose Action → Rescan Disks."))),
            })
        } else {
            self.login(cx)
        };
        let mut body = column()
            .id("body")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .items_center()
            .p_6()
            .gap_4();
        if self.busy {
            body = body.child(hint(self.t("확인 중…", "Working…")));
        } else if !self.error.is_empty() {
            body = body.child(div().text_color(rgb(0x963d21)).child(self.message()));
        }
        column()
            .size_full()
            .gap_0()
            .text_color(rgb(0x113f4b))
            .bg(rgb(0xf4f7f7))
            .child(bar)
            .child(body.child(content))
    }
}
