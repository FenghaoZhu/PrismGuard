//! 设置: language, the tray program, the Flare service, keeping the records, what PrismGuard keeps elsewhere.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::charts::num;
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, GOOD, c, icon};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::Outcome;
use std::time::Duration;

impl Home {
    /// Takes off what let the containers see your folders themselves (pg_win::acl), as you: the folders are yours
    fn forget_folder_look(&self) {
        if let Some(list) = self.data.store.as_ref().and_then(|s| s.load_blob(pg_win::acl::BLOB)) {
            pg_win::acl::remove_all(&String::from_utf8_lossy(&list));
            if let Some(s) = &self.data.store {
                let _ = s.save_blob(pg_win::acl::BLOB, b"");
            }
        }
    }

    /// Whether the tray program runs, and what it can't do here
    pub(crate) fn agent_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        if self.data.demo {
            return Some(self.banner(self.tr("示例数据：以下程序和记录均为虚构。", "Made-up data: the programs and records below are invented."), t.accent));
        }
        if let Some(e) = &self.data.error {
            return Some(self.banner(self.tr(&format!("无法打开记录文件夹：{e}"), &format!("Can't open the records folder: {e}")), tone(Outcome::Blocked)));
        }
        if !self.data.agent {
            let b = self.btn("start-agent", self.tr("启动", "Start"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                if let Err(e) = crate::sys::start_agent() {
                    s.note = Some(e.to_string());
                }
                cx.notify();
            }));
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(tone(Outcome::Seen).opacity(0.08))
                    .border_1()
                    .border_color(tone(Outcome::Seen).opacity(0.35))
                    .child(div().flex_1().text_color(tone(Outcome::Seen)).child(self.tr("托盘里的 PrismGuard 没有运行，现在不记录。", "PrismGuard isn't running in the tray: nothing is recorded.")))
                    .child(b),
            );
        }
        if !self.data.settings.flare {
            return Some(self.banner(self.tr("照明弹已关，现在不记录。", "Flare is off: nothing is recorded."), t.dim));
        }
        let dns = self.data.status.get("dns").cloned().unwrap_or_default();
        // with the service running, it records the server names itself
        if (dns.starts_with("unavailable") || dns.starts_with("error")) && self.data.svc != crate::service::State::Running {
            return Some(self.banner(
                self.tr(
                    "网址没有记录：在下方安装照明弹服务即可。",
                    "Sites aren't recorded: install the Flare service below.",
                ),
                tone(Outcome::Seen),
            ));
        }
        None
    }

    /// What the service can't do, or missed
    pub(crate) fn service_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.data.demo {
            return None;
        }
        match &self.data.svc {
            crate::service::State::NotTheService(o) => Some(self.banner(self.tr(&format!("管道 \\\\.\\pipe\\PrismGuard 不是 PrismGuard 服务创建的（创建者：{o}），已忽略。"), &format!("The pipe \\\\.\\pipe\\PrismGuard wasn't created by the PrismGuard service (creator: {o}); ignored.")), tone(Outcome::Blocked))),
            crate::service::State::Running if self.data.svc_lost > 0 => Some(self.banner(self.tr(&format!("照明弹服务漏记了 {} 个事件，文件和网络记录可能不完整。", self.data.svc_lost), &format!("The Flare service missed {} events; file and network records may be incomplete.", self.data.svc_lost)), tone(Outcome::Seen))),
            crate::service::State::Running if self.data.settings.places.is_empty() => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(self.banner(self.tr("还没有受保护的文件夹，服务不记录任何文件。", "No protected folders yet: the service records no files."), tone(Outcome::Seen)).flex_1())
                    .child(self.btn("add-places-now", self.tr("添加受保护的文件夹", "Add protected folders"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        s.open(Page::Sub(Sub::Places));
                        cx.notify();
                    }))),
            ),
            _ => None,
        }
    }

    /// What was found out about the Flare service, as a few words and a colour
    fn svc_state(&self) -> (String, Hsla) {
        use pg_win::svc::Svc;
        let t = self.t;
        let paused = self.data.svc_status["paused"] == true;
        match (&self.data.svc, self.data.svc_info.state) {
            (crate::service::State::NotTheService(_), _) => (self.tr("服务连不上", "Can't reach the service"), tone(Outcome::Blocked)),
            (crate::service::State::Running, _) if paused => (self.tr("已安装 · 已暂停", "Installed · paused"), c(FLARE)),
            (crate::service::State::Running, _) => (self.tr("已安装 · 正在运行", "Installed · running"), c(GOOD)),
            (_, Svc::Absent) => (self.tr("未安装", "Not installed"), t.dim),
            (_, Svc::Pending) => (self.tr("正在启动或停止…", "Starting or stopping…"), c(FLARE)),
            (_, Svc::Running) => (self.tr("已安装 · 等待响应…", "Installed · waiting for a reply…"), c(FLARE)),
            (_, Svc::Stopped) => (self.tr("已安装 · 未运行", "Installed · not running"), c(FLARE)),
            (_, Svc::Unknown) => (self.tr("已安装 · 状态未知", "Installed · state unknown"), c(FLARE)),
        }
    }

    /// The detected state as a small pill
    fn svc_pill(&self) -> Div {
        let (s, color) = self.svc_state();
        let running = self.data.svc == crate::service::State::Running && self.data.svc_status["paused"] != true;
        div().flex().flex_none().items_center().gap(px(6.)).px(px(10.)).py(px(2.)).rounded_full().bg(color.opacity(0.13)).border_1().border_color(color.opacity(0.3)).child(self.live_dot(color, 6., running)).child(div().text_size(px(12.)).text_color(color).child(s))
    }

    /// Something under way, in place of the buttons: a softly pulsing dot and what is being done
    pub(crate) fn waiting(&self, id: &'static str, s: String) -> AnyElement {
        let t = self.t;
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(8.))
            .rounded(px(10.))
            .bg(crate::ui::look::w(0.05))
            .border_1()
            .border_color(t.line)
            // the graphics card pulses it (a timed transformation), without the window being drawn again each frame
            .child(div().id(id).size(px(8.)).child(icon("ball", 8., c(FLARE)).with_timed_transformation(TimedTransformation::new(Duration::from_millis(700)).from(Transformation::alpha(0.25)).to(Transformation::alpha(1.)).with_easing(Easing::EaseInOut).alternate())))
            .child(div().text_size(px(13.)).text_color(t.dim).child(s))
            .into_any_element()
    }

    /// Runs one of the service's actions through UAC; until it is done, says so in place of the buttons, so nothing is
    /// clicked twice
    pub(crate) fn svc_action(&mut self, words: &[&str], doing: String, done: String, not: String, cx: &mut Context<Self>) {
        if self.svc_busy.is_some() {
            return;
        }
        if self.data.demo {
            self.note = Some(self.tr("示例数据：按钮不会改动服务。", "Made-up data: the buttons don't change the service."));
            cx.notify();
            return;
        }
        self.svc_busy = Some(doing);
        self.elevated_change(words.iter().map(|w| w.to_string()).collect(), done, not, cx);
        cx.notify();
    }

    /// The service's buttons, as fit what PrismGuard detects: only "install" when it isn't installed; once installed,
    /// "remove" instead, with "start" when it is stopped, "pause" or "resume" and "stop" when it runs, and "update"
    /// when this folder has a newer one. 🛡: Windows asks an administrator (UAC).
    pub(crate) fn svc_buttons(&self, cx: &mut Context<Self>) -> Div {
        use pg_win::svc::Svc;
        let row = div().flex().flex_wrap().items_center().gap(px(10.));
        if let Some(b) = &self.svc_busy {
            return row.child(self.waiting("svc-busy", b.clone()));
        }
        // the service answering on its pipe means it is installed and running, whatever else was read
        let running = self.data.svc == crate::service::State::Running;
        let state = if running { Svc::Running } else { self.data.svc_info.state };
        let paused = self.data.svc_status["paused"] == true;
        let admin = |s: String| format!("{s} 🛡");
        match state {
            Svc::Absent => row.child(self.icon_btn("svc-install", "shield", admin(self.tr("安装服务", "Install the service")), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let (doing, done, not) = (s.tr("正在安装服务…", "Installing the service…"), s.tr("照明弹服务已安装并启动。", "The Flare service is installed and running."), s.tr("服务未安装", "The service wasn't installed"));
                s.svc_action(&["install-service"], doing, done, not, cx);
            }))),
            Svc::Pending => row.child(self.waiting("svc-pending", self.tr("Windows 正在启动或停止服务…", "Windows is starting or stopping the service…"))),
            _ => {
                let mut row = row;
                if running {
                    row = row.child(if paused {
                        self.btn("svc-resume", self.tr("恢复记录", "Resume recording"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                            let ok = pg_win::pipe::ask(&serde_json::json!({"op": "resume"})).is_ok_and(|r| r["ok"] == true);
                            s.note = Some(if ok { s.tr("已恢复记录。", "Recording resumed.") } else { s.tr("服务拒绝了请求。", "The service refused.") });
                            cx.notify();
                        }))
                    } else {
                        self.btn("svc-pause", admin(self.tr("暂停记录", "Pause recording")), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                            let (doing, done, not) = (s.tr("正在暂停…", "Pausing…"), s.tr("照明弹服务已暂停记录。", "The Flare service paused recording."), s.tr("未暂停", "Not paused"));
                            s.svc_action(&["pause"], doing, done, not, cx);
                        }))
                    });
                    // network cut-offs stay without it (they are lasting WFP filters); it starts again with Windows
                    row = row.child(self.btn("svc-stop", admin(self.tr("停止服务", "Stop the service")), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        let (doing, done, not) = (s.tr("正在停止服务…", "Stopping the service…"), s.tr("照明弹服务已停止，点“启动服务”可恢复。", "The Flare service has stopped; click \"Start the service\" to resume."), s.tr("服务未停止", "The service didn't stop"));
                        s.svc_action(&["stop-service"], doing, done, not, cx);
                    })));
                } else if state == Svc::Stopped {
                    row = row.child(self.btn("svc-start", admin(self.tr("启动服务", "Start the service")), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        let (doing, done, not) = (s.tr("正在启动服务…", "Starting the service…"), s.tr("照明弹服务已启动。", "The Flare service is running."), s.tr("服务未启动", "The service didn't start"));
                        s.svc_action(&["start-service"], doing, done, not, cx);
                    })));
                }
                if self.data.svc_outdated {
                    row = row.child(self.btn("svc-update", admin(self.tr("更新服务", "Update the service")), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        let (doing, done, not) = (s.tr("正在更新服务，请在 UAC 窗口中确认…", "Updating the service: confirm in the UAC window…"), s.tr("照明弹服务已更新并重新启动。", "The Flare service was updated and restarted."), s.tr("服务未更新", "The service wasn't updated"));
                        s.svc_action(&["install-service"], doing, done, not, cx);
                    })));
                }
                row.child(self.btn("svc-remove", admin(self.tr("卸载服务", "Remove the service")), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                    let (doing, done, not) = (s.tr("正在卸载服务…", "Uninstalling the service…"), s.tr("照明弹服务已卸载，它设的断网已一并撤销。", "The Flare service was removed, along with its cut-offs."), s.tr("服务未卸载", "The service wasn't removed"));
                    s.svc_action(&["remove-service"], doing, done, not, cx);
                })))
            }
        }
    }

    /// The Flare service on the Flare page: what was detected, in one line, and the button that fits
    pub(crate) fn service_strip(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let (_, color) = self.svc_state();
        let running = self.data.svc == crate::service::State::Running;
        let what = match self.data.svc_info.state {
            _ if running => self.tr("记录谁打开、修改、删除了受保护文件夹中的文件，以及程序连接的服务器。", "Records who opens, changes or deletes files in protected folders, and which servers programs connect to."),
            pg_win::svc::Svc::Absent => self.tr("可选。记录程序动了受保护文件夹里的哪些文件、连了哪些服务器；还能让程序断网。", "Optional. Records which files in protected folders programs touch and which servers they reach; can also cut programs off the network."),
            _ => self.tr("已安装但未运行：不记录文件和网络。", "Installed but not running: files and network aren't recorded."),
        };
        let more = div()
            .id("svc-more")
            .flex()
            .items_center()
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(t.dim)
            .cursor_pointer()
            .hover(|s| s.text_color(t.text))
            .child(self.tr("详情", "Details"))
            .child(icon("chevron", 13., t.dim))
            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.open(Page::Sub(Sub::Service));
                cx.notify();
            }));
        self.glass_box(div())
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(14.))
            .child(div().size(px(38.)).flex_none().rounded(px(11.)).bg(color.opacity(0.14)).border_1().border_color(color.opacity(0.3)).flex().items_center().justify_center().child(icon("shield", 20., color)))
            .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(4.)).child(div().flex().items_center().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(self.tr("照明弹服务", "Flare service"))).child(self.svc_pill()).when(self.data.svc_outdated, |d| d.child(self.chip(self.tr("有新版", "update available"), c(FLARE))))).child(div().text_color(t.dim).text_size(px(12.)).child(what)))
            .child(div().flex_none().flex().items_center().gap(px(12.)).child(self.svc_buttons(cx)).child(more))
    }

    pub(crate) fn service_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let mut card = self
            .card()
            .child(div().flex().items_center().gap(px(10.)).child(icon("shield", 18., t.accent)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(self.tr("照明弹服务", "The Flare service"))).child(div().text_size(px(12.)).text_color(t.faint).child(self.tr("状态", "Status"))).child(self.svc_pill()));
        // what can be done comes first, the explanation after it
        if self.data.svc_outdated && !self.data.demo {
            card = card.child(self.banner(self.tr("Program Files 中的服务与这一版不一致：点“更新服务”。", "The service in Program Files doesn't match this version: click \"Update the service\"."), tone(Outcome::Seen)));
        }
        card = card
            .child(self.svc_buttons(cx))
            .child(self.tr(
                "可选。记录程序动了受保护文件夹里的哪些文件、连了哪些服务器、有没有偷听键盘；还能让程序断网。",
                "Optional. Records which files in protected folders programs touch, which servers they reach, whether one listens to the keyboard; can also cut programs off the network.",
            ))
            .child(self.dimtext(self.tr("在后台运行，开机就在，不用登录。", "Runs in the background from start-up, before you sign in.")));
        let running = self.data.svc == crate::service::State::Running;
        let paused = self.data.svc_status["paused"] == true;
        if let crate::service::State::NotTheService(o) = &self.data.svc {
            card = card.child(self.dimtext(self.tr(&format!("连到的不是 PrismGuard 的服务（{o}），已忽略。"), &format!("That isn't PrismGuard's service ({o}); ignored."))));
        }
        if running {
            let (read, lost, places) = (self.data.svc_events, self.data.svc_lost, self.data.svc_places.len());
            let counts = if paused {
                self.tr(&format!("看过 {read} 个系统事件，只保存和你有关的 · 漏看 {lost} 个 · 监视 {places} 个文件夹 · 已暂停记录"), &format!("{read} system events looked at, only what concerns you is kept · {lost} missed · {places} folders watched · recording paused"))
            } else {
                self.tr(&format!("看过 {read} 个系统事件，只保存和你有关的 · 漏看 {lost} 个 · 监视 {places} 个文件夹"), &format!("{read} system events looked at, only what concerns you is kept · {lost} missed · {places} folders watched"))
            };
            card = card.child(div().text_color(t.dim).text_size(px(12.)).child(counts));
            let kept = num((self.data.events.len() + self.data.aside.len()) as u32);
            card = card.child(self.dimtext(self.tr(&format!("最近 7 天共保存 {kept} 条记录，以前几天的已按小时合并。"), &format!("{kept} records kept from the last 7 days; those of earlier days are put together by the hour."))));
            if let Some(parts) = self.data.svc_status["parts"].as_object() {
                // parts of the service that don't work here
                for (k, v) in parts {
                    let v = v.as_str().unwrap_or("");
                    if !matches!(k.as_str(), "flush" | "records folder") && v != "ok" {
                        card = card.child(self.dimtext(format!("{k}: {v}")));
                    }
                }
            }
        }
        card.child(self.shield_note())
    }

    /// PrismGuard's parts outside its own folder, and a button that takes them all away
    pub(crate) fn system_card(&self, cx: &mut Context<Self>) -> Div {
        let guarded = self.data.guarded.len();
        let service = self.data.svc_info.state != pg_win::svc::Svc::Absent;
        let folder = crate::sys::system_dir();
        let has_folder = !self.data.demo && folder.exists();
        // folders all users share that an administrator opened to PrismGuard's containers (crate::service::share_read)
        let shared_list = std::path::PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join(r"PrismGuard\shared-read.txt");
        let shared = if self.data.demo { 0 } else { std::fs::read_to_string(&shared_list).map(|t| t.lines().filter(|l| !l.is_empty()).count()).unwrap_or(0) };
        let mut card = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(self.tr("PrismGuard 在程序文件夹以外的内容", "What PrismGuard keeps outside its folder")));
        if self.memo("installed", 5, crate::sys::installed) {
            card = card.child(self.banner(
                self.tr("PrismGuard 由安装程序安装：在 Windows “设置 → 应用 → 已安装的应用”中卸载，会一并移除下列内容（需 UAC 确认）。", "PrismGuard was installed with its installer: uninstalling it in Windows Settings → Apps → Installed apps also removes what is listed below (UAC confirmation needed)."),
                self.t.accent,
            ));
        }
        card = card.child(self.dimtext(if self.memo("installed", 5, crate::sys::installed) {
            self.tr(
                "你打开的功能在系统里留下的东西，可以一键全部移除。",
                "What the features you turned on left in Windows. Remove it all in one go.",
            )
        } else {
            self.tr(
                "你打开的功能在系统里留下的东西，可以一键全部移除。",
                "What the features you turned on left in Windows. Remove it all in one go.",
            )
        }));
        let parts = [
            (guarded > 0, if guarded == 1 { self.tr("1 个始终受保护的程序", "1 always-protected program") } else { self.tr(&format!("{guarded} 个始终受保护的程序"), &format!("{guarded} always-protected programs")) }),
            (service, self.tr("照明弹服务", "the Flare service")),
            (has_folder, folder.display().to_string()),
            (shared > 0, self.tr(&format!("{shared} 个对容器开放的共用文件夹"), &format!("{shared} shared folders opened to containers"))),
        ];
        let now: Vec<String> = parts.iter().filter(|(on, _)| *on).map(|(_, s)| s.clone()).collect();
        let list = now.join(" · ");
        card = card.child(div().text_color(self.t.dim).child(if now.is_empty() { self.tr("现在：没有需要管理员删除的内容。", "Now: nothing that needs an administrator to remove.") } else { self.tr(&format!("现在：{list}"), &format!("Now: {list}")) }));
        if !now.is_empty() {
            card = card.child(div().flex().child(self.btn("remove-all", self.tr("全部移除 🛡", "Remove all of it 🛡"), false).text_color(tone(Outcome::Blocked)).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let done = if crate::sys::installed() {
                    s.tr("已全部移除。", "All removed.")
                } else {
                    s.tr("已全部移除，现在可以删除 PrismGuard 的文件夹。", "All removed; PrismGuard's folder can now be deleted.")
                };
                let not = s.tr("未能全部移除", "Not everything was removed");
                s.forget_folder_look();
                s.elevated_change(vec!["remove-all".into()], done, not, cx);
                cx.notify();
            }))));
        }
        card
    }

    /// 设置: the language here; the rest open as pages
    pub(crate) fn settings(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(14.));
        // the language in use; a click opens the list of all, each name in its own language and font
        let t = self.t;
        let cur = self.lang();
        let pick = div()
            .id("lang-pick")
            .role(Role::ComboBox)
            .aria_label(format!("{} · {}", tr("语言", "Language"), cur.native()))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.line)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(div().font_family(cur.font()).child(cur.native()))
            .child(icon("down", 12., t.dim))
            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.lang_open = true;
                cx.notify();
            }));
        let mut anchor = div().relative().flex_none().child(pick);
        if self.lang_open {
            let rows = pg_core::Lang::ALL.into_iter().map(|l| {
                let on = l == cur;
                div()
                    .id(SharedString::from(format!("lang-{}", l.code())))
                    .role(Role::MenuItemRadio)
                    .aria_label(l.native())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .when(on, |d| d.bg(t.accent.opacity(0.14)))
                    .child(div().w(px(14.)).flex_none().text_color(t.accent).child(if on { "✓" } else { "" }))
                    .child(div().flex_1().font_family(l.font()).child(l.native()))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.lang_open = false;
                        if s.lang() != l {
                            s.data.settings.lang = l;
                            pg_core::i18n::set(l);
                            s.data.save();
                            s.relabel(cx);
                        }
                        cx.notify();
                    }))
            });
            let list = div()
                .id("lang-list")
                .occlude()
                .mt(px(6.))
                .w(px(220.))
                .p(px(6.))
                .rounded(px(10.))
                .bg(t.sheet)
                .border_1()
                .border_color(t.line)
                .shadow_lg()
                .flex()
                .flex_col()
                .children(rows)
                .on_mouse_down_out(cx.listener(|s, _: &MouseDownEvent, _, cx| {
                    s.lang_open = false;
                    cx.notify();
                }));
            anchor = anchor.child(deferred(anchored().anchor(Anchor::TopRight).child(list)).with_priority(1));
        }
        let lang = self.card().child(div().flex().items_center().gap(px(10.)).child(icon("lang", 18., self.t.accent)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tr("语言", "Language"))).child(anchor));
        body = body.child(lang).child(self.look_card(cx));
        if let Some(n) = &self.note {
            body = body.child(self.notice(n.clone(), self.t.accent));
        }
        let tray = match (self.data.agent, self.data.settings.flare) {
            (true, true) => tr("在托盘里运行 · 照明弹开着，正在记录", "In the tray · Flare is on, recording"),
            (true, false) => tr("在托盘里运行 · 照明弹关着，不记录", "In the tray · Flare is off, not recording"),
            (false, _) => tr("没有在运行", "Not running"),
        };
        let (svc, _) = self.svc_state();
        let guarded = self.data.guarded.len();
        let mut parts = vec![];
        if guarded > 0 {
            parts.push(tr(&format!("{guarded} 个始终受保护的程序"), &format!("{guarded} always-protected programs")));
        }
        if self.data.svc_info.state != pg_win::svc::Svc::Absent {
            parts.push(tr("照明弹服务", "the Flare service"));
        }
        let foot = if parts.is_empty() { tr("没有：只有它自己的文件夹和记录文件夹", "None: only its own folder and its records folder") } else { tr(&format!("现在：{}", parts.join("、")), &format!("Now: {}", parts.join(", "))) };
        body = body.child(
            self.table()
                .child(self.menu_row("m-tray", "power", self.t.accent, tr("托盘里的 PrismGuard", "PrismGuard in the tray"), tray, None, Page::Sub(Sub::Tray), cx))
                .child(self.menu_row("m-service", "shield", self.t.accent, tr("照明弹服务", "Flare service"), svc, Some(self.svc_pill().into_any_element()), Page::Sub(Sub::Service), cx))
                .child(self.menu_row("m-footprint", "folder", self.t.accent, tr("PrismGuard 在别处放的东西", "What PrismGuard keeps elsewhere"), foot, None, Page::Sub(Sub::Footprint), cx))
                .child(self.menu_row("m-records", "lock", self.t.accent, tr("记录的保存", "Keeping the records"), tr("加密存在这台电脑上，网址留 7 天、其余 30 天；可以全部删除", "Encrypted on this computer; server names 7 days, the rest 30; can all be deleted"), None, Page::Sub(Sub::Records), cx)),
        );
        if crate::update::available() {
            body = body.child(self.update_card(cx));
        }
        body.child(self.dimtext(format!("PrismGuard {} · PolyForm Noncommercial 1.0.0", env!("CARGO_PKG_VERSION"))))
    }

    /// Asks GitHub for a new version (update.rs): when you click, or by itself at most once a day
    pub(crate) fn check_updates(&mut self, by_hand: bool) {
        let now = pg_store::now();
        let Some(store) = self.data.store.as_ref() else { return };
        let last = store.load_blob(crate::update::CHECKED).and_then(|b| String::from_utf8_lossy(&b).trim().parse::<u64>().ok());
        if by_hand || crate::update::due(self.data.settings.updates, crate::update::available(), last, now) {
            let _ = store.save_blob(crate::update::CHECKED, now.to_string().as_bytes());
            crate::update::check();
        }
    }

    /// The installed PrismGuard's updates: where it stands, a button, and the daily check's switch
    fn update_card(&self, cx: &mut Context<Self>) -> Div {
        use crate::update::State;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mine = env!("CARGO_PKG_VERSION");
        let state = crate::update::state();
        let status = match &state {
            State::Idle => tr(&format!("现在是 {mine}"), &format!("This is {mine}")),
            State::Checking => tr("正在检查…", "Checking…"),
            State::Latest => tr(&format!("{mine} 已是最新版本"), &format!("{mine} is the newest version")),
            State::Found(r) => tr(&format!("有新版本 {}", r.version), &format!("Version {} is out", r.version)),
            State::Downloading(p) => tr(&format!("正在下载新版本… {p}%"), &format!("Downloading the new version… {p}%")),
            State::Starting => tr("正在安装新版本，PrismGuard 会自动重新打开", "Installing the new version; PrismGuard opens again by itself"),
            State::Failed(w) => tr(&format!("检查没成功：{w}"), &format!("The check didn't work: {w}")),
            State::InstallFailed(w, _) => tr(&format!("更新没成功：{w}"), &format!("The update didn't work: {w}")),
        };
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().size(px(34.)).flex_none().rounded(px(10.)).bg(self.t.accent.opacity(0.13)).border_1().border_color(self.t.accent.opacity(0.26)).flex().items_center().justify_center().child(icon("update", 18., self.t.accent)))
            .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child(tr("更新", "Updates"))).child(div().text_size(px(12.)).text_color(self.t.dim).child(status)));
        match state {
            State::Found(r) | State::InstallFailed(_, r) => {
                row = row.child(self.btn("update-go", tr("更新", "Update"), true).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    crate::update::install(r.clone());
                    cx.notify();
                })));
            }
            State::Checking | State::Downloading(_) | State::Starting => {}
            _ => {
                row = row.child(self.btn("update-check", tr("检查更新", "Check for updates"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                    s.check_updates(true);
                    cx.notify();
                })));
            }
        }
        self.card().child(row).child(self.toggle("updates", tr("每天自动检查一次", "Check once a day by itself"), self.data.settings.updates).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.data.settings.updates = !s.data.settings.updates;
            s.data.save();
            cx.notify();
        })))
    }

    pub(crate) fn tray_card(&self, cx: &mut Context<Self>) -> Div {
        let flare = self.data.settings.flare;
        let starts = self.memo("starts", 3, crate::sys::agent_starts_with_windows);
        let in_menu = self.memo("in-menu", 3, crate::sys::in_start_menu);
        self.card()
            .child(self.dimtext(self.tr(
                "关掉窗口后，PrismGuard 仍在右下角托盘里记录。",
                "Closing the window leaves PrismGuard recording in the tray.",
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().child(match (self.data.agent, flare) {
                        (true, true) => self.tr("在托盘里运行 · 照明弹开着，正在记录", "In the tray · Flare is on, recording"),
                        (true, false) => self.tr("在托盘里运行 · 照明弹关着，不记录", "In the tray · Flare is off, not recording"),
                        (false, _) => self.tr("托盘里的 PrismGuard 没有在运行", "PrismGuard isn't running in the tray"),
                    }))
                    .when(!self.data.agent && !self.data.demo, |d| {
                        d.child(self.btn("agent-start", self.tr("启动", "Start"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                            if let Err(e) = crate::sys::start_agent() {
                                s.note = Some(e.to_string());
                            }
                            cx.notify();
                        })))
                    })
                    .child(self.btn("quit", self.tr("退出 PrismGuard", "Quit PrismGuard"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        if !s.data.demo {
                            crate::sys::quit_all();
                        }
                        cx.quit();
                    }))),
            )
            .child(self.toggle("autostart", self.tr("登录 Windows 后自动启动（只对你）", "Start when you sign in to Windows (only for you)"), starts).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if !crate::sys::set_agent_starts_with_windows(!starts) {
                    s.note = Some(s.tr("没能改开机自启动。", "Couldn't change starting with Windows."));
                }
                s.data.settings.autostart = !starts;
                s.data.save();
                s.forget_memo();
                cx.notify();
            })))
            .child(self.toggle("start-menu", self.tr("在开始菜单里放 PrismGuard", "Put PrismGuard in the Start menu"), in_menu).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if let Err(e) = crate::sys::set_in_start_menu(!in_menu) {
                    s.note = Some(e.to_string());
                }
                s.forget_memo();
                cx.notify();
            })))
            .child(self.toggle("notify", self.tr("程序第一次读剪贴板、用设备或加入开机自启动时发通知", "Notify when a program first reads the clipboard, uses a device or starts with Windows"), self.data.settings.notify).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.data.settings.notify = !s.data.settings.notify;
                s.data.save();
                cx.notify();
            })))
    }

    pub(crate) fn records_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let dir = self.data.store.as_ref().map(|s| s.dir().to_path_buf()).unwrap_or_default();
        let d2 = dir.clone();
        let label = if self.confirm_wipe { self.tr("再点一次：删除全部记录，不能恢复", "Click again: delete every record; can't be undone") } else { self.tr("删除全部记录（设置和规则保留）", "Delete all records (settings and rules stay)") };
        self.card()
            .child(self.tr(
                "加密存在这台电脑上，网址保留 7 天，其余 30 天，从不上传。",
                "Stored encrypted on this computer; server names are kept 7 days, the rest 30 days; never uploaded.",
            ))
            .child(div().flex().items_center().gap(px(10.)).child(div().flex_1().text_color(t.dim).text_size(px(12.)).child(self.nice(&dir.display().to_string()))).child(self.btn("open-dir", self.tr("打开文件夹", "Open folder"), false).on_click(cx.listener(move |_, _: &ClickEvent, _, _| crate::sys::open_folder(&d2)))))
            .child(div().flex().child(self.btn("wipe", label, false).text_color(tone(Outcome::Blocked)).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                if s.confirm_wipe {
                    s.confirm_wipe = false;
                    let user = s.data.svc_status["user"].as_str().unwrap_or("").to_string();
                    s.data.forget();
                    s.tweens.borrow_mut().clear();
                    *s.app_cache.borrow_mut() = None;
                    if user.is_empty() || s.data.demo {
                        s.note = Some(s.tr("记录已全部删除。", "Every record was deleted."));
                    } else {
                        let (done, not) = (s.tr("记录已全部删除，包括照明弹服务的。", "Every record was deleted, including the Flare service's."), s.tr("你的记录删了；照明弹服务的记录没删（UAC 没有确认）。", "Your records were deleted; the Flare service's weren't (UAC wasn't confirmed)."));
                        s.elevated_change(vec!["forget".into(), "--user".into(), user], done, not, cx);
                    }
                } else {
                    s.confirm_wipe = true;
                }
                cx.notify();
            }))))
    }

    /// 外观: dark or light, the backdrop, how see-through it is, the accent colour
    fn look_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let look = self.data.settings.look;
        let row = |name: String, parts: Div| div().flex().items_center().gap(px(12.)).child(div().w(px(84.)).flex_none().text_color(t.dim).child(name)).child(parts);
        let with = move |f: &dyn Fn(&mut pg_core::Look)| {
            let mut l = look;
            f(&mut l);
            l
        };
        use pg_core::Backdrop::*;
        let tone = self.choices("look-tone", vec![tr("深色", "Dark"), tr("浅色", "Light")], Some(look.light as usize), move |s, i, window, cx| {
            let l = pg_core::Look { light: i == 1, ..s.data.settings.look };
            s.set_look(l, window, cx);
        }, cx);
        let order = [Acrylic, Mica, Solid];
        let back = self.choices("look-back", vec![tr("亚克力", "Acrylic"), tr("云母", "Mica"), tr("不透明", "Opaque")], order.iter().position(|b| *b == look.backdrop), move |s, i, window, cx| {
            let l = pg_core::Look { backdrop: order[i], ..s.data.settings.look };
            s.set_look(l, window, cx);
        }, cx);
        let clear = self.choices("look-clear", vec![tr("低", "Low"), tr("中", "Medium"), tr("高", "High")], Some(look.clear as usize), move |s, i, window, cx| {
            let l = pg_core::Look { clear: i as u8, ..s.data.settings.look };
            s.set_look(l, window, cx);
        }, cx);
        let swatches = div().flex().gap(px(10.)).children(crate::ui::look::ACCENTS.iter().enumerate().map(|(i, v)| {
            let on = look.accent as usize == i;
            let to = with(&|l| l.accent = i as u8);
            div()
                .id(("accent", i))
                .size(px(26.))
                .rounded_full()
                .border_2()
                .border_color(if on { t.text } else { t.line })
                .p(px(3.))
                .cursor_pointer()
                .child(div().size_full().rounded_full().bg(rgb(*v)))
                .on_click(cx.listener(move |s, _: &ClickEvent, window, cx| {
                    s.set_look(to, window, cx);
                }))
        }));
        let mut card = self.card().child(div().flex().items_center().gap(px(10.)).child(icon("settings", 18., t.accent)).child(div().font_weight(FontWeight::SEMIBOLD).child(tr("外观", "Look"))));
        card = card.child(row(tr("颜色", "Colours"), tone)).child(row(tr("背景", "Background"), back));
        if look.backdrop != Solid {
            card = card.child(row(tr("透明度", "See-through"), clear));
        }
        card.child(row(tr("强调色", "Accent"), swatches))
    }

    /// Puts on a look: saved, the colours made again, the backdrop asked of Windows
    pub(crate) fn set_look(&mut self, look: pg_core::Look, window: &mut Window, cx: &mut Context<Self>) {
        self.data.settings.look = look;
        self.data.save();
        self.t = crate::ui::look::theme(&look);
        if self.can_glass {
            self.glass = crate::ui::glass::apply(window, &look);
        }
        let colors = [self.t.text, self.t.faint, self.t.accent, self.t.accent.opacity(0.32)];
        for f in [self.search.clone(), self.pick_search.clone()].into_iter().chain(self.own_fields.clone()) {
            f.update(cx, |f, cx| {
                f.set_colors(colors);
                cx.notify();
            });
        }
        cx.notify();
    }
}
