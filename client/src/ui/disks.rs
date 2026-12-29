use super::*;

#[derive(PartialEq, Eq, Debug)]
enum Owner {
    Local,
    Remote,
    Unknown,
}

fn owner(local: Option<&str>, client: &str) -> Owner {
    match local {
        Some(name) if name == client => Owner::Local,
        Some(_) => Owner::Remote,
        None => Owner::Unknown,
    }
}

impl Client {
    fn status(&self, state: &str) -> Div {
        match state {
            "connected" => tag(self.t("세션 연결됨", "Active session"), 0x116747, 0xdef6e9),
            "published" => tag(self.t("연결 대기", "Waiting"), 0x235991, 0xe7f0fc),
            "offline" => tag(self.t("게시 안 됨", "Unpublished"), MUTED, 0xecf0f2),
            _ => tag(self.t("확인 필요", "Check state"), RUST, WARM),
        }
    }
    pub(super) fn inventory(&self, server: &Server, compact: bool, cx: &Context<Self>) -> Div {
        let data = &server.dashboard;
        let ready = data.ready && server.pc.is_some() && !self.stale;
        let location = data.locations.iter().position(|l| l.usable());
        let refresh = self.button(
            "reload",
            self.t("새로 고침", "Refresh"),
            cx,
            |s, _, cx| {
                let api = s.server.as_ref().unwrap().api.clone();
                s.work(cx, Stage::Refresh, move |_| {
                    Ok((Some(Server::load(api)?), Page::Inventory))
                });
            },
        );
        let create = self
            .button(
                "create",
                self.t("＋  새 디스크", "＋  New disk"),
                cx,
                move |s, w, cx| {
                    let (Some(location), Some((_, ip))) =
                        (location, s.server.as_ref().and_then(|srv| srv.pc.as_ref()))
                    else {
                        return;
                    };
                    s.location = location;
                    s.ip.update(cx, |v, cx| v.set_value(ip.to_string(), w, cx));
                    s.name.update(cx, |v, cx| v.set_value("", w, cx));
                    s.navigate(Page::Create, w, cx);
                },
            )
            .primary()
            .disabled(self.busy || !ready || location.is_none());
        let mut body = column().flex_1().min_h_0().gap_4().child(
            row()
                .flex_shrink_0()
                .child(heading(self.t("가상 디스크", "Virtual disks")))
                .child(
                    strong(data.disks.len().to_string())
                        .rounded_md()
                        .bg(rgb(0xdfeaec))
                        .text_color(rgb(0x3c5966))
                        .px_2()
                        .text_sm(),
                )
                .child(spaced())
                .child(if self.stale {
                    refresh.primary()
                } else {
                    refresh
                })
                .child(create),
        );
        if !self.stale {
            if !data.ready {
                body = body.child(notice(
                    self.t(
                        "서버 상태를 확인할 수 없습니다. 새로 고침을 눌러 다시 확인하세요.",
                        "Server state unavailable. Refresh to check again.",
                    ),
                    true,
                ));
            } else if server.pc.is_none() {
                body=body.child(notice(self.t("이 PC를 식별할 수 없습니다. iSCSI 초기자(iscsicpl)와 네트워크를 확인한 뒤 새로 고치세요.","Cannot identify this PC. Check the iSCSI initiator (iscsicpl) and network, then refresh."),true));
            } else if location.is_none() {
                body=body.child(notice(self.t("새 디스크를 만들 수 있는 저장소가 없습니다. 웹에서 저장소 설정과 여유 공간을 확인하세요.","No storage available for a new disk. Check storage settings and free space on the web."),false));
            }
        }
        let mut rows = column().gap_0();
        let head = row()
            .h(px(42.))
            .flex_shrink_0()
            .px_4()
            .bg(rgb(0xf7f9fa))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(hint(self.t("디스크 이름", "Disk name")).flex_1().min_w_0())
            .child(fixed(132.).child(hint(self.t("서버 상태", "Server state"))))
            .child(fixed(113.).child(hint(self.t("할당된 PC", "Assigned PC"))))
            .child(
                fixed(87.)
                    .text_right()
                    .child(hint(self.t("용량", "Capacity"))),
            )
            .child(fixed(76.));
        for (i, d) in data.disks.iter().enumerate() {
            let assigned = owner(server.pc.as_ref().map(|(name, _)| name.as_str()), &d.client);
            let owner_label = match assigned {
                Owner::Local => self.t("이 PC", "This PC"),
                Owner::Remote => self.t("다른 PC", "Other PC"),
                Owner::Unknown => self.t("확인 불가", "Unknown"),
            };
            let disk = d.clone();
            let detail = self
                .button(
                    ("disk", i),
                    self.t("자세히", "Details"),
                    cx,
                    move |s, w, cx| s.navigate(Page::Selected(disk.clone(), None), w, cx),
                )
                .w(px(76.))
                .disabled(self.busy || self.stale);
            let name = d.name.clone();
            let icon = if d.split.is_some() { SERVER } else { DRIVE };
            let title = row()
                .flex_1()
                .gap_2()
                .overflow_hidden()
                .when(!compact, |r| r.child(symbol(icon)))
                .child(
                    column()
                        .gap_0()
                        .flex_1()
                        .child(strong(name.clone()).truncate())
                        .child(hint(if d.split.is_some() {
                            self.t("분할 디스크", "Split disk")
                        } else {
                            "RAW"
                        })),
                );
            let status = if self.stale || !data.ready {
                self.status("unknown")
            } else {
                self.status(&d.state)
            };
            rows = rows.child(
                row()
                    .px_4()
                    .h(px(if compact { 63. } else { 74. }))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(0xe6edef))
                    .child(title)
                    .child(fixed(132.).flex().child(status))
                    .child(
                        fixed(113.)
                            .child(strong(owner_label).text_sm())
                            .child(hint(d.ip.to_string())),
                    )
                    .child(
                        fixed(87.)
                            .text_right()
                            .text_sm()
                            .child(format!("{} GiB", d.size >> 30)),
                    )
                    .child(fixed(76.).child(detail.tooltip(name))),
            );
        }
        let mut table = block()
            .flex_1()
            .min_h_0()
            .gap_0()
            .overflow_hidden()
            .child(head);
        if data.disks.is_empty() {
            let mut empty = column()
                .flex_1()
                .items_center()
                .justify_center()
                .child(symbol(DRIVE))
                .child(strong(self.t("아직 디스크가 없습니다", "No disks yet")));
            if ready && location.is_some() {
                empty = empty.child(hint(self.t(
                    "새 디스크를 눌러 이 PC에 연결할 디스크를 만드세요.",
                    "Select New disk to create one for this PC.",
                )));
            }
            table = table.child(empty);
        } else {
            table = table.child(scroller("disks", rows));
        }
        body = body.child(table);
        if let Some((_, ip)) = &server.pc {
            body = body.child(
                row()
                    .gap_2()
                    .flex_shrink_0()
                    .child(glyph(PC, 17., MUTED))
                    .child(hint(format!("{}   {ip}", self.t("이 PC", "This PC")))),
            );
        }
        body
    }
    pub(super) fn details(
        &self,
        server: &Server,
        disk: &Disk,
        device: Option<&Device>,
        cx: &Context<Self>,
    ) -> Div {
        let connected = disk.state == "connected";
        let mine = owner(
            server.pc.as_ref().map(|(name, _)| name.as_str()),
            &disk.client,
        );
        let enabled = server.dashboard.ready
            && mine == Owner::Local
            && matches!(disk.state.as_str(), "offline" | "published" | "connected");
        let mut data = column().child(
            row()
                .child(symbol(DRIVE))
                .child(
                    column()
                        .gap_0()
                        .flex_1()
                        .child(disk_title(&disk.name))
                        .child(hint(format!(
                            "{} GiB   ·   {}",
                            disk.size >> 30,
                            if disk.split.is_some() {
                                self.t("분할 디스크", "Split disk")
                            } else {
                                "RAW"
                            }
                        ))),
                )
                .child(self.status(if server.dashboard.ready {
                    &disk.state
                } else {
                    "unknown"
                })),
        );
        let mut actions = footer();
        let mut main = None;
        if !enabled {
            data = data.child(notice(
                match mine {
                    Owner::Remote => self.t(
                        "다른 PC에 할당된 디스크입니다. 이 PC에서는 조회만 할 수 있습니다.",
                        "Assigned to another PC. Details are read-only here.",
                    ),
                    Owner::Unknown => self.t(
                        "이 PC를 확인할 수 없어 조회만 가능합니다.",
                        "This PC is unidentified. Details are read-only.",
                    ),
                    Owner::Local => self.t(
                        "상태가 확인될 때까지 조회만 가능합니다.",
                        "Read-only until the disk state is verified.",
                    ),
                },
                false,
            ));
        } else if !connected {
            let d = disk.clone();
            let title = if d.state == "offline" {
                self.t("게시하고 연결", "Publish and connect")
            } else {
                self.t("연결", "Connect")
            };
            data = data
                .child(
                    column()
                        .gap_1()
                        .child(
                            self.field(
                                self.t("디스크 CHAP 비밀번호", "Disk CHAP password"),
                                &self.chap,
                            )
                            .flex_none(),
                        )
                        .child(hint(self.t(
                            "저장된 비밀번호를 사용하려면 비워 두세요.",
                            "Leave blank to use the saved password.",
                        ))),
                )
                .child(self.boot_option(cx));
            main = Some(
                self.button("connect", title, cx, move |s, w, cx| {
                    let entered = s.chap.read(cx).value().to_string();
                    s.chap.update(cx, |v, cx| v.set_value("", w, cx));
                    let server = s.server.as_ref().unwrap().clone();
                    let boot = s.boot;
                    let d = d.clone();
                    s.work(cx, Stage::Connect, move |progress| {
                        open(server, d, entered, boot, progress)
                    });
                })
                .primary(),
            );
        } else {
            let d = disk.clone();
            let verify = self.button(
                "verify",
                if device.is_some() {
                    self.t("상태 다시 확인", "Recheck disk")
                } else {
                    self.t("Windows 디스크 확인", "Check Windows disk")
                },
                cx,
                move |s, _, cx| {
                    let server = s.server.as_ref().unwrap().clone();
                    let d = d.clone();
                    s.work(cx, Stage::Inspect, move |_| {
                        let updated = Server::load(server.api)?;
                        updated
                            .dashboard
                            .check(server.dashboard.portal, &d, "connected")?;
                        let device = initiator::inspect(updated.dashboard.portal, &d)?;
                        Ok((Some(updated), Page::Selected(d, Some(device))))
                    });
                },
            );
            if let Some(dev) = device {
                let state = if dev.offline {
                    tag(self.t("오프라인", "Offline"), MUTED, 0xe5eaec)
                } else {
                    tag(self.t("온라인", "Online"), 0x116747, 0xdef6e9)
                };
                data=data.child(row().rounded_lg().bg(rgb(BG)).p_4().child(glyph(PC,23.,MUTED))
                    .child(strong(format!("{} {}",self.t("Windows 디스크","Windows disk"),dev.number)).text_size(px(18.)))
                    .child(state).child(spaced()).child(verify))
                    .child(notice(if dev.offline{self.t("디스크 관리에서 번호와 용량을 확인하세요. 연결을 해제해도 서버 게시는 유지됩니다.","Check the number and size in Disk Management. Disconnecting leaves the target published.")}else{self.t("해제하려면 파일을 닫고 디스크 관리(diskmgmt.msc)에서 해당 디스크만 오프라인으로 전환한 뒤 상태를 다시 확인하세요.","To disconnect, close files, take only this disk offline in Disk Management (diskmgmt.msc), then recheck the disk.")},false))
                    .child(strong(self.t("기존 디스크는 초기화하지 마세요.","Never initialize an existing disk.")).text_sm().text_color(rgb(RUST)));
                let d = disk.clone();
                let dev = dev.clone();
                let offline = dev.offline;
                main = Some(
                    self.button(
                        "release",
                        self.t("이 세션 연결 해제", "Disconnect this session"),
                        cx,
                        move |s, _, cx| {
                            let server = s.server.as_ref().unwrap().clone();
                            let d = d.clone();
                            let dev = dev.clone();
                            s.work(cx, Stage::Disconnect, move |_| {
                                initiator::release(&server.api, server.dashboard.portal, &d, &dev)?;
                                Ok((Some(Server::load(server.api)?), Page::Inventory))
                            });
                        },
                    )
                    .disabled(self.busy || !offline),
                );
            } else {
                data=data.child(notice(self.t("서버 세션이 연결되어 있습니다. 이 PC의 디스크 번호와 온라인 상태를 확인하세요.","The server session is active. Check the Windows disk number and online state on this PC."),false));
                main = Some(verify.primary());
            }
        }
        let toggle = if self.expanded {
            self.t("−  연결 정보 접기", "−  Hide connection details")
        } else {
            self.t("＋  연결 정보", "＋  Connection details")
        };
        data = data.child(
            row().border_t_1().border_color(rgb(LINE)).pt_2().child(
                self.button("technical", toggle, cx, |s, _, _| s.expanded = !s.expanded)
                    .ghost()
                    .small(),
            ),
        );
        if self.expanded {
            for (idx, (label, value)) in [
                (self.t("이름", "Name"), disk.name.clone()),
                (
                    self.t("포털", "Portal"),
                    server.dashboard.portal.to_string(),
                ),
                ("LUN", "1".into()),
                (self.t("대상 IQN", "Target IQN"), disk.target.clone()),
                ("PC IQN", disk.client.clone()),
                ("PC IPv4", disk.ip.to_string()),
            ]
            .into_iter()
            .enumerate()
            {
                let v = value.clone();
                data = data.child(
                    row()
                        .child(fixed(95.).child(hint(label)))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_family("Consolas")
                                .text_sm()
                                .child(value.clone()),
                        )
                        .child(
                            self.button(
                                ("copy", idx),
                                self.t("복사", "Copy"),
                                cx,
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(v.clone()))
                                },
                            )
                            .small()
                            .tooltip(value),
                        ),
                );
            }
            if disk.split.is_none() && disk.state != "offline" {
                data = data.child(hint(self.t(
                    "RAW 디스크를 확장하려면 연결을 끊고 웹에서 게시를 해제하세요.",
                    "To expand a RAW disk, disconnect and unpublish it on the web.",
                )));
            }
        }
        if enabled && disk.can_grow() && (!connected || device.is_some()) {
            let d = disk.clone();
            let dev = device.cloned();
            let label = if disk.experimental_growth() {
                self.t("디스크 확장 · 시험 기능", "Expand disk · Experimental")
            } else {
                self.t("디스크 확장", "Expand disk")
            };
            actions = actions
                .child(self.button("grow", label, cx, move |s, w, cx| {
                    s.total.update(cx, |v, cx| v.set_value("", w, cx));
                    s.navigate(Page::Grow(d.clone(), dev.clone(), None), w, cx);
                }))
                .child(spaced());
        }
        if let Some(button) = main {
            actions = actions.child(button);
        } else {
            actions = actions.child(self.button(
                "close",
                self.t("닫기", "Close"),
                cx,
                |s, w, cx| s.navigate(Page::Inventory, w, cx),
            ));
        }
        if device.is_some_and(|d| d.persistent) {
            actions = column()
                .flex_shrink_0()
                .gap_0()
                .child(
                    hint(self.t(
                        "세션을 해제해도 Windows 시작 시 자동 연결은 유지됩니다.",
                        "Startup reconnection stays registered after disconnect.",
                    ))
                    .px_5()
                    .py_2()
                    .bg(rgb(BG)),
                )
                .child(actions);
        }
        framed("details", data, actions)
    }
}

#[cfg(test)]
mod tests {
    use super::{Owner, owner};
    #[test]
    fn cannot_identify_is_not_another_pc() {
        assert_eq!(owner(None, "me"), Owner::Unknown);
        assert_eq!(owner(Some("me"), "me"), Owner::Local);
        assert_eq!(owner(Some("me"), "them"), Owner::Remote);
    }
}
