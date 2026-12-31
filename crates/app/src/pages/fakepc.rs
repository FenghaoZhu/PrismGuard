//! 假电脑 (the made-up computer, part of the mask): which one programs see, for all of them and for one, and the one
//! filled in by hand (pg_core::fakepc).

use crate::home::Home;
use crate::ui::kit::tone;
use crate::ui::look::{MASK, c, icon};
use gpui::prelude::FluentBuilder;
use gpui::*;
use pg_core::Outcome;
use pg_core::fakepc::{AUTO, FIELDS, MODELS, OWN, Pc, REAL};

impl Home {
    /// The computer a program sees with this choice
    pub(crate) fn seen_pc(&self, exe: &str, choice: &str) -> Pc {
        let s = &self.data.settings;
        let secret = self.memo("mask-secret", 3600, || self.data.store.as_ref().map(|s| s.mask_secret()).unwrap_or_else(|| b"made-up data".to_vec()));
        pg_core::fakepc::pc(choice, &s.own_pc, &pg_core::fakepc::noise(&secret, s.fake_turn, exe))
    }

    /// A choice in words
    pub(crate) fn fake_name(&self, choice: &str) -> String {
        match choice {
            AUTO => self.tr("每个程序一台不同的电脑", "A different computer for every program"),
            OWN => self.tr("我自己填的电脑", "The one I filled in"),
            REAL => self.tr("真的电脑", "The real computer"),
            _ => {
                let (zh, en) = MODELS.iter().find(|m| m.id == choice).map(|m| m.called).unwrap_or_default();
                self.tr(zh, en)
            }
        }
    }

    /// Whether the made-up computer can be shown to a program at all (64-bit, not .NET)
    pub(crate) fn can_fake(&self, exe: &str) -> bool {
        self.data.demo || self.memo(&format!("maskable {exe}"), 60, || pg_win::maskable(exe)) != Some(false)
    }

    /// The made-up computer a program sees as things are set now; None: the real one
    pub(crate) fn wears(&self, r: &pg_core::AppRule, exe: &str) -> Option<String> {
        let s = &self.data.settings;
        let guarded = self.data.is_guarded(exe);
        let contained = (r.contained || guarded) && (s.net || guarded);
        s.fake_for(&pg_core::AppRule { contained, ..r.clone() }).filter(|_| self.can_fake(exe)).map(str::to_string)
    }

    /// Every choice, the one in use marked; `first`: "as for all programs", on one program's page
    fn fake_choices(&self, first: Option<String>, cur: &str, exe: &str, pick: impl Fn(&mut Home, String) + Clone + 'static, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let brief = |choice: &str| {
            let p = self.seen_pc(exe, choice);
            // a home-built one is known by its board
            let what = if p.model == "System Product Name" { p.board.clone() } else { p.field("model") };
            if what.starts_with(&p.maker) { what } else { format!("{} · {what}", p.maker) }
        };
        let mut rows: Vec<(String, String, String)> = vec![];
        if let Some(all) = first {
            rows.push((String::new(), self.tr("和其他程序一样", "As for all programs"), all));
            rows.push((AUTO.into(), self.tr("自动选一台", "One picked for it"), brief(AUTO)));
        } else {
            rows.push((AUTO.into(), self.fake_name(AUTO), self.tr("推荐：几个软件对不上号，认不出是同一台电脑", "Recommended: programs can't tell they run on the same computer")));
        }
        rows.extend(MODELS.iter().map(|m| (m.id.to_string(), self.fake_name(m.id), brief(m.id))));
        rows.push((OWN.into(), self.fake_name(OWN), if self.data.settings.own_pc.is_empty() { self.tr("还没有填，先用自动生成的", "Nothing filled in yet: made up for you") } else { brief(OWN) }));
        rows.push((REAL.into(), self.fake_name(REAL), self.tr("不隐藏：它能认出这台电脑", "Hides nothing: it can recognise this computer")));
        let mut table = self.table().id("fake-choices").role(Role::RadioGroup);
        for (i, (code, name, what)) in rows.into_iter().enumerate() {
            let on = code == cur;
            let pick = pick.clone();
            table = table.child(
                div()
                    .id(SharedString::from(format!("fake-{i}")))
                    .role(Role::RadioButton)
                    .aria_label(name.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(t.rule)
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .child(div().size(px(16.)).flex_none().rounded_full().border_1().border_color(if on { c(MASK) } else { t.faint }).flex().items_center().justify_center().when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(c(MASK)))))
                    .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(name)).child(div().text_color(t.dim).text_size(px(12.)).truncate().child(what)))
                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        pick(s, code.clone());
                        s.data.save();
                        cx.notify();
                    })),
            );
        }
        div().child(table)
    }

    /// The parts of a made-up computer, one per line
    fn fake_parts(&self, p: &Pc) -> Div {
        let t = self.t;
        self.card().gap(px(6.)).children(FIELDS.iter().map(|(k, zh, en, _)| div().flex().gap(px(12.)).child(div().w(px(150.)).flex_none().text_color(t.dim).child(self.tr(zh, en))).child(div().flex_1().min_w(px(0.)).child(p.field(k)))))
    }

    /// The boxes for the computer filled in by hand
    fn fake_form(&self, focus: &str, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let mut card = self.card().child(div().font_weight(FontWeight::SEMIBOLD).child(self.fake_name(OWN))).child(self.dimtext(self.tr("空着的会自动生成。改完点“保存”，程序下次启动时生效。", "What you leave empty is made up for you. Click Save; it applies the next time a program starts.")));
        for ((key, zh, en, _), field) in FIELDS.iter().zip(&self.own_fields) {
            let focused = focus == *key;
            card = card.child(
                div().flex().items_center().gap(px(12.)).child(div().w(px(150.)).flex_none().text_color(t.dim).child(self.tr(zh, en))).child(
                    div()
                        .flex_1()
                        .h(px(32.))
                        .px(px(11.))
                        .flex()
                        .items_center()
                        .rounded(px(9.))
                        .bg(crate::ui::look::w(0.055))
                        .border_1()
                        .border_color(if focused { t.accent.opacity(0.65) } else { crate::ui::look::w(0.1) })
                        .text_size(px(13.))
                        .child(field.clone()),
                ),
            );
        }
        card.child(div().flex().gap(px(10.)).child(self.btn("own-save", self.tr("保存", "Save"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.save_own(cx);
            cx.notify();
        }))))
    }

    /// Keeps what was typed; names what can't be used
    fn save_own(&mut self, cx: &mut Context<Self>) {
        let mut own = std::collections::BTreeMap::new();
        let mut bad = vec![];
        for ((key, zh, en, _), field) in FIELDS.iter().zip(&self.own_fields) {
            let typed = field.read(cx).text.trim().to_string();
            if typed.is_empty() {
                continue;
            }
            match pg_core::fakepc::checked(key, &typed) {
                Some(v) => _ = own.insert(key.to_string(), v),
                None => bad.push(self.tr(zh, en)),
            }
        }
        if bad.is_empty() {
            for ((key, ..), field) in FIELDS.iter().zip(&self.own_fields) {
                let v = own.get(*key).cloned().unwrap_or_default();
                field.update(cx, |f, cx| f.set_text(v, cx));
            }
            self.data.settings.own_pc = own;
            self.data.save();
            self.note = Some(self.tr("已保存，程序下次启动时生效。", "Saved; it applies the next time a program starts."));
        } else {
            let list = bad.join(pg_core::i18n::sep());
            self.note = Some(self.tr(
                &format!("没有保存，这几项不能用：{list}。电脑名只能用字母、数字和 -，最多 15 个；网卡地址是 12 位，例如 50-EB-F6-12-34-56。"),
                &format!("Not saved; these can't be used: {list}. A computer name has letters, digits and - only, 15 at most; a network card address has 12 digits, such as 50-EB-F6-12-34-56."),
            ));
        }
    }

    /// 假电脑: which one all programs see
    pub(crate) fn fake_page(&self, focus: &str, cx: &mut Context<Self>) -> Div {
        let cur = self.data.settings.fake.clone();
        let mut body = div().flex().flex_col().gap(px(12.)).child(self.dimtext(self.tr(
            "关进容器的程序，和打开了“在程序内部替换”的程序，看到的是这里选的电脑，不是真的。单个程序可以在它自己的页面里另选。",
            "Programs in a container, and those with \"Replace inside the program\" on, see the computer chosen here, not the real one. A single program can have another one, on its own page.",
        )));
        if !self.data.settings.mask {
            body = body.child(self.banner(self.tr("隐匿面具已整体关闭：现在它们看到的是真的电脑。", "Mask is off: they see the real computer now."), tone(Outcome::Seen)));
        }
        body = body.child(self.fake_choices(None, &cur, "", |s, code| s.data.settings.fake = code, cx));
        if cur == OWN {
            body = body.child(self.fake_form(focus, cx));
        }
        if cur != REAL {
            body = body.child(self.card().child(div().flex().items_center().gap(px(12.)).child(icon("mask", 16., c(MASK))).child(div().flex_1().child(self.tr("换一批：电脑名、网卡地址等全部重新生成", "Make new ones: names, network addresses and the rest are made up again"))).child(self.btn("fake-again", self.tr("换一批", "Make new ones"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.data.settings.fake_turn = s.data.settings.fake_turn.wrapping_add(1);
                s.data.save();
                s.note = Some(s.tr("已换，程序下次启动时生效；有的程序会要求重新登录。", "Done; it applies the next time a program starts. Some may ask you to sign in again."));
                cx.notify();
            })))));
        }
        body.child(self.dimtext(self.tr(
            "换成另一台电脑后，有的程序会当成新设备，要求重新登录。处理器型号、内存大小、显卡（绘图时）、局域网 IP 和 Windows 用户名仍是真的。",
            "A program that sees another computer may take it for a new device and ask you to sign in again. The processor, the memory, the graphics card (when drawing), the local IP address and your Windows user name stay real.",
        )))
    }

    /// The made-up computer of one program: the choice, and what it sees
    pub(crate) fn fake_card(&self, rule: &pg_core::AppRule, exe: &str, name: &str, focus: &str, cx: &mut Context<Self>) -> Div {
        let s = &self.data.settings;
        let mut body = div().flex().flex_col().gap(px(12.)).child(self.section(self.tr("它看到的电脑", "The computer it sees"), div()));
        if !self.can_fake(exe) {
            return body.child(self.banner(self.tr("这是 32 位或 .NET 程序，戴不上假电脑：它看到的是真的电脑。", "A 32-bit or .NET program can't be shown a made-up computer: it sees the real one."), tone(Outcome::Seen)));
        }
        if !rule.contained && !rule.mask_inject && !self.data.is_guarded(exe) {
            body = body.child(self.dimtext(self.tr("关进容器，或打开上面的“在程序内部替换”后才起作用。", "Applies in a container, or with \"Replace inside the program\" above on.")));
        }
        let (e, n) = (exe.to_string(), name.to_string());
        body = body.child(self.fake_choices(Some(self.fake_name(&s.fake)), &rule.fake, exe, move |s, code| s.data.settings.app_mut(&e, &n).fake = code, cx));
        if rule.fake == OWN {
            body = body.child(self.fake_form(focus, cx));
        }
        let choice = s.fake_choice(rule);
        if choice != REAL {
            body = body.child(self.section(self.tr("它会看到", "What it sees"), div())).child(self.fake_parts(&self.seen_pc(exe, choice)));
        }
        body
    }
}
