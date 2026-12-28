//! The folders a program may use in its container: its own, the ones you allowed, the ones PrismGuard opened, its chats.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, GOOD, NET, c, icon};
use gpui::*;
use pg_core::Outcome;

impl Home {
    /// The chat-history folders of this chat program that are on this computer (made up in the demo)
    pub(crate) fn chat_here(&self, exe: &str) -> Vec<String> {
        if self.data.demo {
            return if exe.contains("示例聊天") { vec![self.docs.join("示例聊天 Files").to_string_lossy().into_owned()] } else { vec![] };
        }
        pg_core::chat_folders(exe).iter().map(|n| self.docs.join(n)).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).collect()
    }

    pub(crate) fn is_chat(&self, exe: &str) -> bool {
        pg_core::chat_program(exe) || (self.data.demo && exe.contains("示例聊天"))
    }

    /// A chat program that keeps its chats in its own settings folder (DingTalk), not in Documents
    pub(crate) fn chats_in_settings(&self, exe: &str) -> bool {
        pg_core::chat_program(exe) && pg_core::chat_folders(exe).is_empty()
    }

    /// The chat-history folders this program may not use yet
    pub(crate) fn chat_missing(&self, exe: &str) -> Vec<String> {
        let rule = self.data.settings.app(exe);
        self.chat_here(exe).into_iter().filter(|f| !rule.is_some_and(|r| r.grants.iter().any(|g| g.eq_ignore_ascii_case(f)))).collect()
    }

    /// Once: chat programs put in their container before chat programs got 下载 get it too, as new ones do
    /// (contain). Taking it away again afterwards stays taken away.
    pub(crate) fn chat_downloads_once(&mut self) {
        let done = self.data.store.as_ref().is_none_or(|st| st.load_blob("chat-downloads").is_some());
        if done || self.data.demo {
            return;
        }
        let d = pg_win::downloads();
        if d.is_dir() {
            let d = d.to_string_lossy().into_owned();
            let mut changed = false;
            for r in self.data.settings.apps.iter_mut().filter(|r| !pg_core::chat_folders(&r.exe).is_empty() && (r.contained || r.always)) {
                if !r.grants.iter().any(|g| g.trim_end_matches('\\').eq_ignore_ascii_case(&d)) {
                    r.grants.push(d.clone());
                    changed = true;
                }
            }
            if changed {
                self.data.save();
            }
        }
        if let Some(st) = &self.data.store {
            let _ = st.save_blob("chat-downloads", b"1");
        }
        self.chat_downloads_settings_once();
    }

    /// Once: the same for the chat programs that keep their chats in their own settings folder (DingTalk), which
    /// weren't counted as chat programs before
    fn chat_downloads_settings_once(&mut self) {
        let done = self.data.store.as_ref().is_none_or(|st| st.load_blob("chat-downloads-2").is_some());
        if done || self.data.demo {
            return;
        }
        let d = pg_win::downloads();
        if d.is_dir() {
            let d = d.to_string_lossy().into_owned();
            let mut changed = false;
            for r in self.data.settings.apps.iter_mut().filter(|r| pg_core::chat_program(&r.exe) && pg_core::chat_folders(&r.exe).is_empty() && (r.contained || r.always)) {
                if !r.grants.iter().any(|g| g.trim_end_matches('\\').eq_ignore_ascii_case(&d)) {
                    r.grants.push(d.clone());
                    changed = true;
                }
            }
            if changed {
                self.data.save();
            }
        }
        if let Some(st) = &self.data.store {
            let _ = st.save_blob("chat-downloads-2", b"1");
        }
    }

    /// For a chat program: whether it may use its chat history, and a button that allows it
    pub(crate) fn chat_card(&self, exe: &str, name: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !self.is_chat(exe) {
            return None;
        }
        if self.chats_in_settings(exe) {
            let own: Vec<String> = pg_win::own_settings(exe).iter().map(|f| format!("「{}」", self.nice(f))).collect();
            return Some(self.banner(
                self.tr(&format!("{name} 的聊天记录在它自己的设置文件夹 {} 里，自动允许。", own.join("、")), &format!("{name} keeps its chats in its own settings folder {}, allowed automatically.", own.join(", "))),
                c(GOOD),
            ));
        }
        let here = self.chat_here(exe);
        let missing = self.chat_missing(exe);
        let first = pg_core::chat_folders(exe).first().copied().unwrap_or("示例聊天 Files");
        let shown = |v: &[String]| v.iter().map(|f| format!("「{}」", self.nice(f))).collect::<Vec<_>>().join("、");
        if here.is_empty() {
            return Some(self.banner(
                self.tr(
                    &format!("「文档\\{first}」里没有 {name} 的聊天记录。放到了别处的话，把那个文件夹加到允许的文件夹。"),
                    &format!("{name}'s chats aren't in Documents\\{first}. If you moved them, add that folder to its allowed folders."),
                ),
                tone(Outcome::Seen),
            ));
        }
        if missing.is_empty() {
            return Some(self.banner(self.tr(&format!("{name} 可以用它的聊天记录文件夹 {}。", shown(&here)), &format!("{name} may use its chat history folder {}.", shown(&here))), c(GOOD)));
        }
        let (e, n, m) = (exe.to_string(), name.to_string(), missing.clone());
        let b = self.btn("allow-chat", self.tr("允许", "Allow"), true).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.allow(&e, &n, &m);
            cx.notify();
        }));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    self.banner(
                        self.tr(&format!("{name} 的聊天记录在 {}，还没允许：在容器里它看不到任何聊天记录。", shown(&missing)), &format!("{name}'s chat history is in {}, not allowed yet: in its container it sees no chats.", shown(&missing))),
                        tone(Outcome::Blocked),
                    )
                    .flex_1(),
                )
                .child(b),
        )
    }

    /// What the container allows without being asked: the program's own folder (read only outside your user folder),
    /// its own settings folder, and for a Chromium program, that its own sandbox is left off (as PrismGuardRun does)
    /// What a program in its container shows when you pick a file in it (the Windows window it opens itself)
    fn dialog_card(&self, name: &str) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        self.card()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(&format!("在 {name} 里选文件、存文件时"), &format!("Picking or saving a file in {name}"))))
            .child(tr(
                &format!("{name} 的“打开”“另存为”窗口里也只能用上面的文件夹。"),
                &format!("In {name}'s Open and Save windows, too, only the folders above can be used."),
            ))
            .child(div().text_color(tone(Outcome::Seen)).child(tr(
                "选文件时 Windows 若提示“无权访问”，点“取消”即可，不要点“继续”。",
                "If Windows says you have no access while you choose a file, click Cancel, not Continue.",
            )))
    }

    fn own_folders_card(&self, exe: &str, name: &str) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let own = std::path::Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let home = format!("{}\\", self.home.to_lowercase());
        let settings = pg_win::own_settings(exe);
        let mut folders = vec![(own.clone(), Some(own.to_lowercase().starts_with(&home)))];
        folders.extend(settings.iter().map(|f| (f.clone(), Some(true))));
        // inside its settings folder but closed to it (Weixin's downloaded update)
        folders.extend(pg_win::own_closed(exe).into_iter().map(|f| (f, None)));
        let mut card = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("自动允许的", "Allowed without asking")));
        for (f, rw) in folders.iter().filter(|(f, _)| !f.is_empty()) {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("folder", 16., t.dim))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(self.nice(f)))
                    .child(div().text_size(px(12.)).text_color(t.dim).child(match rw {
                        Some(true) => tr("能读也能写", "read and write"),
                        Some(false) => tr("只能读", "read only"),
                        None => tr("关着", "closed"),
                    })),
            );
        }
        if !pg_win::own_closed(exe).is_empty() {
            card = card.child(self.dimtext(tr(
                &format!("关着的是 {name} 下载的更新。要更新，从官网下载安装。"),
                &format!("The closed one holds {name}'s downloaded updates. To update, install it from its website."),
            )));
        }
        let local = pg_win::local();
        if settings.iter().any(|f| std::path::Path::new(f).starts_with(&local)) {
            card = card.child(self.dimtext(tr(
                &format!("{name} 在容器里能找到自己的设置和登录信息。"),
                &format!("{name} finds its settings and sign-in in its container."),
            )));
        }
        if pg_win::chromium(exe) {
            // whole sentences: Weixin carries the sandbox in one part, the others are Chromium programs
            card = card.child(self.dimtext(if exe.to_lowercase().ends_with("weixin.exe") {
                tr(
                    &format!("{name} 已为容器调整好。"),
                    &format!("{name} is set up for its container."),
                )
            } else {
                tr(
                    &format!("{name} 已为容器调整好。"),
                    &format!("{name} is set up for its container."),
                )
            }));
        }
        card
    }

    pub(crate) fn grants_page(&self, key: &str, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let Some(a) = self.data.app(key).cloned() else {
            return body.child(self.dimtext(tr("没有这个程序的记录。", "No records of this program.")));
        };
        let (exe, name) = (a.exe.clone(), a.name.clone());
        let rule = self.data.settings.app(&exe).cloned().unwrap_or_default();
        if !rule.contained && !self.data.is_guarded(&exe) {
            let (e, n) = (exe.clone(), name.clone());
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(self.banner(tr(&format!("{name} 没有关进容器：这些文件夹在关进容器后才起作用。"), &format!("{name} isn't in a container: these folders apply only once it is.")), t.dim).flex_1())
                    .child(self.mini_switch("contain-here", tr("关进容器", "Container"), false, c(NET)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.toggle_contained(&e, &n);
                        cx.notify();
                    }))),
            );
        }
        body = body.child(self.dimtext(tr(
            "在容器里，它只能用这里的文件夹。",
            "In its container it can use only these folders.",
        )));
        if let Some(card) = self.chat_card(&exe, &name, cx) {
            body = body.child(card);
        }
        let (e5, n5) = (exe.clone(), name.clone());
        let add = self.icon_btn("add-grant", "plus", tr("添加文件夹", "Add a folder"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            let (e, n) = (e5.clone(), n5.clone());
            s.pick_folder(move |s, g| s.allow(&e, &n, &[g]), cx);
            cx.notify();
        }));
        body = body.child(self.section(tr(&format!("允许的文件夹（{} 个）", rule.grants.len()), &format!("Allowed folders ({})", rule.grants.len())), add));
        let mut table = self.table().id("grants").role(Role::List);
        if rule.grants.is_empty() {
            table = table.child(div().p(px(16.)).child(self.dimtext(tr("还没有。", "None yet."))));
        }
        for (i, g) in rule.grants.iter().enumerate() {
            let (e4, g4) = (exe.clone(), g.clone());
            table = table.child(
                div()
                    .id(ElementId::NamedInteger("grant".into(), i as u64))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(t.rule)
                    .child(icon("folder", 18., c(NET)))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(self.nice(g)))
                    .child(self.btn(format!("rm-grant-{i}"), tr("移除", "Remove"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        if let Some(r) = s.data.settings.apps.iter_mut().find(|r| r.exe == e4.to_lowercase()) {
                            r.grants.retain(|x| x != &g4);
                        }
                        s.data.save();
                        cx.notify();
                    }))),
            );
        }
        body = body.child(table).child(self.own_folders_card(&exe, &name)).children(self.learned_card(&exe, cx)).children(self.shared_card(Some(&exe), cx)).child(self.dialog_card(&name));
        // folders it was refused, offered
        let mut offers: Vec<(String, u32)> = vec![];
        for ((_, target), n) in &a.blocked {
            if let Some(f) = self.offer(&exe, target) {
                match offers.iter_mut().find(|(x, _)| x.eq_ignore_ascii_case(&f)) {
                    Some(o) => o.1 += n,
                    None => offers.push((f, *n)),
                }
            }
        }
        if !offers.is_empty() {
            body = body.child(self.section(tr("被挡住的文件夹", "Refused folders"), div()));
            let mut table = self.table();
            for (i, (f, n)) in offers.into_iter().enumerate() {
                let (e, nm, f2) = (exe.clone(), name.clone(), f.clone());
                table = table.child(
                    div()
                        .id(ElementId::NamedInteger("offer".into(), i as u64))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(10.))
                        .border_b_1()
                        .border_color(t.rule)
                        .child(icon("folder", 18., t.faint))
                        .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(self.nice(&f))).child(div().text_size(px(12.)).text_color(tone(Outcome::Blocked)).child(tr(&format!("被挡 {n} 次"), &format!("refused {n}×")))))
                        .child(self.btn(format!("allow-offer-{i}"), tr("允许", "Allow"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.allow(&e, &nm, std::slice::from_ref(&f2));
                            cx.notify();
                        }))),
                );
            }
            body = body.child(table);
        }
        body.child(self.table().child(self.menu_row(
            "m-grant-places",
            "folder",
            c(FLARE),
            tr("受保护的文件夹", "Protected folders"),
            tr("对容器里的程序都关着，除非在这里单独允许它们本身或其中的子文件夹", "Closed to programs in a container unless one of them, or a folder inside, is allowed here on its own"),
            Some(self.count(self.data.settings.places.len().to_string())),
            Page::Sub(Sub::Places),
            cx,
        )))
    }

    /// Folders all users share that contained programs (or `exe` alone) were refused: only an administrator can open
    /// them, read-only, to PrismGuard's containers (the 🛡 button; crate::service::share_read). None when there are none.
    pub(crate) fn shared_card(&self, exe: Option<&str>, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut folders: Vec<(String, Vec<String>)> = vec![];
        for (e, d) in self.data.shared_need.iter().filter(|(e, _)| exe.is_none_or(|x| x.eq_ignore_ascii_case(e))) {
            let name = self.data.app(&crate::data::key_of("", e)).map(|a| a.name.clone()).unwrap_or_else(|| pg_win::describe(e));
            match folders.iter_mut().find(|f| f.0.eq_ignore_ascii_case(d)) {
                Some(f) if !f.1.contains(&name) => f.1.push(name),
                Some(_) => {}
                None => folders.push((d.clone(), vec![name])),
            }
        }
        if folders.is_empty() {
            return None;
        }
        let mut card = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("要管理员才能放行的共用文件夹", "Shared folders only an administrator can open")));
        for (d, who) in &folders {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("folder", 16., t.dim))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(self.nice(d)))
                    .child(div().text_size(px(12.)).text_color(t.dim).child(tr(&format!("{} 想读", who.join("、")), &format!("{} wanted to read it", who.join(", "))))),
            );
        }
        let paths: Vec<String> = folders.iter().map(|f| f.0.clone()).collect();
        card = card.child(self.dimtext(tr(
            "电脑上所有用户共用的文件夹。放行后，受保护的程序都能读，不能改。",
            "Folders all users of this computer share. Once opened, protected programs can read them, not change them.",
        )));
        card = card.child(div().flex().child(self.btn("share-read", tr("放行（只读）🛡", "Open (read only) 🛡"), true).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            let mut words = vec!["share-read".to_string()];
            words.extend(paths.iter().cloned());
            let (done, not) = (s.tr("已放行：受保护的程序下次启动时能读这些文件夹。", "Opened: protected programs can read these folders from their next start."), s.tr("没有放行", "Not opened"));
            s.elevated_change(words, done, not, cx);
            cx.notify();
        }))));
        Some(card)
    }

    /// The folders of its own PrismGuard found and allowed `exe` by itself (pg_core::Learned), each with a way to take
    /// it back. None when there are none.
    fn learned_card(&self, exe: &str, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let dirs = self.data.learned.of(exe);
        if dirs.is_empty() {
            return None;
        }
        let mut card = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("PrismGuard 自己放行的", "Opened by PrismGuard itself")));
        card = card.child(self.dimtext(tr(
            "它自己的数据，PrismGuard 已自动放行。",
            "Its own data, opened by PrismGuard automatically.",
        )));
        for (i, d) in dirs.iter().enumerate() {
            let (e, d2) = (exe.to_string(), d.clone());
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("folder", 16., c(NET)))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(self.nice(d)))
                    .child(self.btn(format!("unlearn-{i}"), tr("收回", "Take back"), false).text_size(px(12.)).py(px(3.)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        if let Some(st) = &s.data.store {
                            let mut l = st.load_blob(pg_core::LEARNED).map(|b| pg_core::Learned::from_text(&String::from_utf8_lossy(&b))).unwrap_or_default();
                            l.take_away(&e, &d2);
                            let _ = st.save_blob(pg_core::LEARNED, l.to_text().as_bytes());
                            s.data.learned = l;
                        }
                        cx.notify();
                    }))),
            );
        }
        let _ = t;
        Some(card)
    }
}
