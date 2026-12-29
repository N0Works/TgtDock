use super::*;
use gpui_component::scroll::ScrollableElement;

fn create_values(name: &str, size: &str, ip: &str, data: &Dashboard) -> Result<(u64, Ipv4Addr)> {
    anyhow::ensure!(
        (1..=48).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
        "name"
    );
    anyhow::ensure!(
        !data.disks.iter().any(|d| d.name.eq_ignore_ascii_case(name)),
        "duplicate"
    );
    let size = size.trim().parse::<u64>().context("size")?;
    anyhow::ensure!((1..=65536).contains(&size), "size");
    let ip = ip.trim().parse::<Ipv4Addr>().context("ip")?;
    anyhow::ensure!(
        !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast(),
        "ip"
    );
    Ok((size, ip))
}

impl Client {
    pub(super) fn login(&self, compact: bool, cx: &Context<Self>) -> Div {
        let title = self.t("서버 로그인", "Sign in to server");
        let mut servers = column().gap_3();
        if self.searching {
            servers = servers.child(hint(
                self.t("서버를 찾고 있습니다…", "Searching the network…"),
            ));
        } else if self.candidates.is_empty() {
            servers = servers.child(hint(self.t(
                "서버를 찾지 못했습니다. 주소를 직접 입력하세요.",
                "No servers found. Enter the address manually.",
            )));
        } else {
            for (i, &candidate) in self.candidates.iter().enumerate() {
                let address = candidate.address;
                let active = self.host.read(cx).value().as_ref() == address.ip().to_string()
                    && self.port.read(cx).value().as_ref() == address.port().to_string();
                let source = if candidate.advertised {
                    "TgtDock"
                } else {
                    self.t("등록된 포털 · 미확인", "Saved portal · unverified")
                };
                let label = address.to_string();
                let b = Button::new(("server", i))
                    .label(label)
                    .w_full()
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, _, w, cx| s.select_server(address, w, cx)));
                servers = servers.child(
                    column()
                        .gap_1()
                        .child(
                            row()
                                .gap_2()
                                .child(glyph(SERVER, 16., TEAL))
                                .child(hint(source)),
                        )
                        .child(if active { b.primary() } else { b }),
                );
            }
        }
        let pad = if compact { 12. } else { 22. };
        let pane = column()
            .w(px(if compact { 218. } else { 264. }))
            .flex_shrink_0()
            .h_full()
            .p(px(pad))
            .bg(rgb(0xeaf3f3))
            .gap_4()
            .child(strong(self.t("로컬 네트워크", "Local network")).text_size(px(17.)))
            .child(scroller("servers", servers))
            .child(
                self.button(
                    "search",
                    self.t("다시 찾기", "Search again"),
                    cx,
                    |s, _, cx| s.search(cx),
                )
                .disabled(self.busy || self.searching)
                .w_full(),
            );
        let mut form = column()
            .gap(px(if compact { 5. } else { 16. }))
            .p(px(pad))
            .child(heading(title).when(compact, |h| h.text_size(px(18.))))
            .child(
                row()
                    .child(
                        self.field(self.t("서버 IPv4 주소", "Server IPv4"), &self.host)
                            .flex_basis(px(138.)),
                    )
                    .child(self.field(self.t("관리 포트", "Web port"), &self.port)),
            )
            .child(self.field(
                self.t("관리자 비밀번호", "Administrator password"),
                &self.password,
            ))
            .child(self.field(self.t("인증서 지문", "Certificate fingerprint"), &self.pin));
        let pin = self.pin.read(cx).value();
        if let Ok(full) = crate::api::normalize(&pin) {
            form = form.child(
                column()
                    .gap_0()
                    .text_color(rgb(TEAL))
                    .font_family("Consolas")
                    .text_size(px(13.))
                    .child(full[..32].to_uppercase())
                    .child(full[32..].to_uppercase()),
            );
        } else {
            form = form.child(hint(self.t(
                "첫 연결 시 컨테이너 로그에서 WebUI certificate SHA-256 값을 복사해 붙여 넣으세요.",
                "On first use, paste WebUI certificate SHA-256 from the trusted container log.",
            )));
        }
        let mut right = column()
            .flex_1()
            .min_h_0()
            .h_full()
            .gap_0()
            .child(scroller("login-fields", form));
        if !self.error.is_empty() {
            let text = if self.created {
                format!(
                    "{} · {}  —  {}",
                    self.affected,
                    self.t("생성 완료", "Created"),
                    self.message()
                )
            } else {
                self.message().to_owned()
            };
            right = right.child(div().px_3().child(notice(text, true)));
        }
        let action = if self.busy {
            self.t("로그인 중…", "Signing in…")
        } else {
            self.t("로그인", "Sign in")
        };
        right = right.child(
            div().flex_shrink_0().px(px(pad)).py_3().child(
                self.button("login", action, cx, Self::sign_in)
                    .primary()
                    .w_full(),
            ),
        );
        column()
            .size_full()
            .justify_center()
            .max_w(px(880.))
            .p(px(if compact { 12. } else { 28. }))
            .child(
                row()
                    .items_start()
                    .h_full()
                    .max_h(px(476.))
                    .gap_0()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(WHITE))
                    .rounded_xl()
                    .overflow_hidden()
                    .child(pane)
                    .child(right),
            )
    }
    pub(super) fn create(&self, server: &Server, cx: &Context<Self>) -> Div {
        let loc = &server.dashboard.locations[self.location];
        let location = loc.id.clone();
        let mut choices = column().gap_1();
        for (i, l) in server
            .dashboard
            .locations
            .iter()
            .enumerate()
            .filter(|(_, l)| l.usable())
        {
            let selected = i == self.location;
            let free = l.free.unwrap_or_default() >> 30;
            let name = l.id.clone();
            choices = choices.child(
                row()
                    .py_1()
                    .px_3()
                    .rounded_md()
                    .when(selected, |r| r.bg(rgb(TINT)))
                    .child(div().flex_1().truncate().child(name.clone()))
                    .child(hint(format!("{free} GiB {}", self.t("남음", "free"))))
                    .child(
                        self.button(
                            ("location", i),
                            if selected {
                                self.t("선택됨", "Selected")
                            } else {
                                self.t("선택", "Select")
                            },
                            cx,
                            move |s, _, _| s.location = i,
                        )
                        .tooltip(name)
                        .small()
                        .disabled(selected || self.busy),
                    ),
            );
        }
        let data=column()
            .child(row().child(self.field(self.t("디스크 이름","Disk name"),&self.name)).child(self.field(self.t("용량 (GiB)","Size (GiB)"),&self.gib)))
            .child(column().gap_2().child(strong(self.t("저장소","Storage")))
                .child(div().max_h(px(104.)).child(choices).overflow_y_scrollbar().id("storage")))
            .child(self.field(self.t("서버에서 보이는 이 PC의 IPv4 주소","PC IPv4 as seen by the server"),&self.ip).flex_none())
            .child(self.boot_option(cx))
            .child(hint(self.t("CHAP 비밀번호는 Windows 자격 증명 관리자에 저장합니다. 디스크는 포맷하지 않습니다.","Windows Credential Manager stores the CHAP password. The disk will not be formatted.")));
        let submit = self
            .button(
                "do-create",
                self.t("만들고 연결", "Create and connect"),
                cx,
                move |s, _, cx| {
                    let name = s.name.read(cx).value().trim().to_string();
                    let server = s.server.as_ref().unwrap().clone();
                    let (gib, ip) = match create_values(
                        &name,
                        &s.gib.read(cx).value(),
                        &s.ip.read(cx).value(),
                        &server.dashboard,
                    ) {
                        Ok(values) => values,
                        Err(e) => {
                            s.error = e.to_string();
                            return;
                        }
                    };
                    let location = location.clone();
                    let boot = s.boot;
                    s.work(cx, Stage::Create, move |progress| {
                        let (iqn, _) = initiator::local(server.dashboard.portal)?;
                        anyhow::ensure!(
                            server.pc.as_ref().is_some_and(|pc| pc.0 == iqn),
                            "identity"
                        );
                        let disk = server.api.create(
                            &server.dashboard,
                            &name,
                            &location,
                            gib,
                            &iqn,
                            ip,
                        )?;
                        // Report the confirmed write before any fallible connection checks.
                        progress(Step::Created);
                        open(server, disk, String::new(), boot, progress)
                    });
                },
            )
            .primary();
        framed(
            "create",
            data,
            footer()
                .child(hint(loc.id.clone()).flex_1().truncate())
                .child(submit),
        )
    }
    pub(super) fn grow(
        &self,
        disk: &Disk,
        device: &Option<Device>,
        total: Option<u64>,
        cx: &Context<Self>,
    ) -> Div {
        let current = disk.size >> 30;
        let mut data = column().child(
            row()
                .child(symbol(DRIVE))
                .child(disk_title(&disk.name).flex_1())
                .child(hint(format!("{current} GiB"))),
        );
        if disk.experimental_growth() {
            let warning = if disk.state == "connected" {
                self.t(
                    "연결을 유지한 채 분할 디스크를 확장하는 시험 기능입니다.",
                    "Experimental online expansion keeps this split disk connected.",
                )
            } else {
                self.t(
                    "연결 대기 중인 분할 디스크 확장은 시험 기능입니다.",
                    "Expanding a split disk while it waits for a connection is experimental.",
                )
            };
            data = data.child(notice(warning, true));
        }
        let d = disk.clone();
        let device = device.clone();
        if let Some(gib) = total {
            data=data.child(row().bg(rgb(TINT)).rounded_lg().p_4().justify_between()
                .child(heading(format!("{current} GiB   →   {gib} GiB"))).child(strong(format!("+{} GiB",gib-current)).text_color(rgb(TEAL))))
                .child(notice(self.t("확장한 디스크는 다시 줄일 수 없습니다. Windows 볼륨 크기는 바뀌지 않습니다.","You cannot shrink the disk afterward. The Windows volume size will not change."),true));
            let previous = d.clone();
            let prev_device = device.clone();
            let edit = self.button(
                "edit",
                self.t("용량 수정", "Edit size"),
                cx,
                move |s, w, cx| {
                    s.navigate(
                        Page::Grow(previous.clone(), prev_device.clone(), None),
                        w,
                        cx,
                    )
                },
            );
            let confirm = self
                .button(
                    "confirm-grow",
                    self.t("확장 실행", "Confirm expansion"),
                    cx,
                    move |s, _, cx| {
                        let mut server = s.server.as_ref().unwrap().clone();
                        let d = d.clone();
                        let device = device.clone();
                        s.work(cx, Stage::Grow, move |_| {
                            let portal = server.dashboard.portal;
                            anyhow::ensure!(initiator::local(portal)?.0 == d.client, "identity");
                            let mut number = None;
                            if d.state == "connected" {
                                let live = initiator::inspect(portal, &d)?;
                                anyhow::ensure!(
                                    device.is_some_and(|old| old.session == live.session),
                                    "identity"
                                );
                                number = Some(live.number);
                            }
                            server.dashboard = server.api.grow(portal, &d, gib)?;
                            Ok((Some(server), Page::Grown(d.name, gib, number)))
                        });
                    },
                )
                .primary();
            return framed("review", data, footer().child(edit).child(confirm));
        }
        let range = format!("{} – 65,536 GiB", current + 1);
        data = data.child(
            column()
                .gap_1()
                .child(
                    self.field(
                        self.t("확장 후 전체 용량 (GiB)", "New total capacity (GiB)"),
                        &self.total,
                    )
                    .flex_none(),
                )
                .child(if self.error == "growth" {
                    notice(
                        format!("{}  {range}", self.t("입력 가능한 용량", "Allowed range")),
                        true,
                    )
                } else {
                    hint(range)
                }),
        );
        let previous = d.clone();
        let prev_device = device.clone();
        let cancel = self.button(
            "cancel-grow",
            self.t("취소", "Cancel"),
            cx,
            move |s, w, cx| {
                s.navigate(Page::Selected(previous.clone(), prev_device.clone()), w, cx)
            },
        );
        let review = self
            .button(
                "review-grow",
                self.t("변경 내용 확인", "Review changes"),
                cx,
                move |s, w, cx| {
                    let gib = s.total.read(cx).value().trim().parse().unwrap_or(0);
                    if d.check_growth(gib).is_err() {
                        s.error = "growth".into();
                        return;
                    }
                    s.navigate(Page::Grow(d.clone(), device.clone(), Some(gib)), w, cx);
                },
            )
            .primary();
        framed("grow", data, footer().child(cancel).child(review))
    }
    pub(super) fn grown(
        &self,
        name: &str,
        gib: u64,
        number: Option<u32>,
        cx: &Context<Self>,
    ) -> Div {
        let mut data = column()
            .child(row().child(symbol(CHECK)).child(heading(
                self.t("서버 디스크를 확장했습니다", "Server disk expanded"),
            )))
            .child(
                row()
                    .child(disk_title(name).flex_1())
                    .child(heading(format!("{gib} GiB"))),
            );
        if let Some(number) = number {
            data = data.child(strong(format!(
                "{} {number}",
                self.t(
                    "확장 전 Windows 디스크 번호",
                    "Windows disk before expansion"
                )
            )));
        }
        data=data.child(notice(self.t("Windows 볼륨 크기는 그대로입니다. 디스크 관리에서 번호와 용량을 확인하세요. 새 용량이 보이지 않으면 ‘동작 → 디스크 다시 검색’을 선택하세요.","The Windows volume is unchanged. Verify the device and size in Disk Management. If needed, choose Action → Rescan Disks."),false));
        framed(
            "grown",
            data,
            footer().child(
                self.button("done", self.t("완료", "Done"), cx, |s, w, cx| {
                    s.navigate(Page::Inventory, w, cx)
                })
                .primary(),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Dashboard, create_values};
    #[test]
    fn validate_create_fields_before_dispatch() {
        let data = Dashboard {
            portal: "192.0.2.1:3260".parse().unwrap(),
            disks: vec![],
            locations: vec![],
            ready: true,
        };
        for (name, size, ip, reason) in [
            ("a b", "1", "192.0.2.2", "name"),
            ("ok", "0", "192.0.2.2", "size"),
            ("ok", "65537", "192.0.2.2", "size"),
            ("ok", "1", "0.0.0.0", "ip"),
        ] {
            assert_eq!(
                create_values(name, size, ip, &data)
                    .unwrap_err()
                    .to_string(),
                reason
            );
        }
        assert!(create_values(&"W".repeat(48), "65536", "192.0.2.2", &data).is_ok());
        assert!(create_values(&"W".repeat(49), "1", "192.0.2.2", &data).is_err());
    }
}
