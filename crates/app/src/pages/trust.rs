//! Programs Flare leaves alone: open-source programs that send nothing about you anywhere (PrismGuard knows a list of
//! them, pg_core::TRUSTED) and the ones you add. Their records are set aside (Data::tidy), not shown or counted;
//! taking one off this list brings its records back.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::look::{FLARE, c, icon};
use gpui::*;

/// One program on the page: its name, the built-in entry it is (by id) or its path, how many records were set aside
struct Row {
    name: String,
    builtin: Option<&'static str>,
    exe: String,
    n: u32,
}

impl Home {
    fn trust_rows(&self) -> Vec<Row> {
        let s = &self.data.settings;
        let mut rows: Vec<Row> = vec![];
        for e in &self.data.aside {
            let b = pg_core::trusted_builtin(&e.exe).map(|t| t.id);
            let found = rows.iter_mut().find(|r| match b {
                Some(id) => r.builtin == Some(id),
                None => r.builtin.is_none() && r.exe.eq_ignore_ascii_case(&e.exe),
            });
            match found {
                Some(r) => r.n += e.count.max(1),
                None => {
                    let name = match pg_core::trusted_builtin(&e.exe) {
                        Some(t) => t.name.to_string(),
                        None => pg_core::shown_name(&e.app, &e.exe, self.lang()),
                    };
                    rows.push(Row { name, builtin: b, exe: e.exe.to_string(), n: e.count.max(1) });
                }
            }
        }
        // the ones you added that did nothing yet
        for exe in &s.trusted {
            if !rows.iter().any(|r| r.exe.eq_ignore_ascii_case(exe)) {
                rows.push(Row { name: pg_win::describe(exe), builtin: None, exe: exe.clone(), n: 0 });
            }
        }
        rows.sort_by(|a, b| b.n.cmp(&a.n).then(a.name.cmp(&b.name)));
        rows
    }

    /// The way to the page, on Flare's page: how many programs are left alone
    pub(crate) fn trust_row(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let rows = self.trust_rows();
        let on: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        let what = if on.is_empty() { tr("开源、不上报的程序", "Open-source programs that report nothing") } else { on.iter().take(4).copied().collect::<Vec<_>>().join(tr("、", ", ").as_str()) };
        self.table().child(self.menu_row("m-trust", "shield", c(FLARE), tr("不监督的程序", "Programs not watched"), what, Some(self.count(on.len().to_string())), Page::Sub(Sub::Trusted), cx))
    }

    /// Whether Flare leaves this program alone, as a switch for its page
    pub(crate) fn trust_toggle(&self, exe: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.data.settings.is_trusted(exe);
        let e = exe.to_lowercase();
        self.toggle("trust", self.tr("照明弹不监督它", "Flare doesn't watch it"), on).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.set_trusted(&e, !on);
            if !on {
                // its records are set aside now: the page that lists it
                s.open(Page::Sub(Sub::Trusted));
            }
            cx.notify();
        }))
    }

    fn set_trusted(&mut self, exe: &str, on: bool) {
        let st = &mut self.data.settings;
        let builtin = pg_core::trusted_builtin(exe).map(|t| t.id.to_string());
        match (builtin, on) {
            (Some(id), true) => st.trust_off.retain(|x| *x != id),
            (Some(id), false) => {
                if !st.trust_off.contains(&id) {
                    st.trust_off.push(id);
                }
            }
            (None, true) => {
                if !st.trusted.iter().any(|t| t.eq_ignore_ascii_case(exe)) {
                    st.trusted.push(exe.to_lowercase());
                }
            }
            (None, false) => st.trusted.retain(|t| !t.eq_ignore_ascii_case(exe)),
        }
        self.data.save();
        self.data.rebuild();
    }

    pub(crate) fn trust_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let add = self.icon_btn("trust-add", "plus", tr("添加程序", "Add a program"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.pick_program(|s, exe| s.set_trusted(&exe, true), cx);
            cx.notify();
        }));
        let body = div().flex().flex_col().gap(px(12.)).child(div().flex().items_center().gap(px(12.)).child(div().flex_1().child(self.dimtext(tr("照明弹不记录这些程序。", "Flare doesn't record these programs.")))).child(add));
        let rows = self.trust_rows();
        if rows.is_empty() {
            return body.child(self.card().child(self.dimtext(tr("还没有。", "None yet."))));
        }
        let mut table = self.table();
        for (i, r) in rows.into_iter().enumerate() {
            let builtin = r.builtin;
            let exe = r.exe.clone();
            let what = if builtin.is_some() { tr("开源", "Open source") } else { self.nice(&r.exe) };
            // one button for every row: watched again (a built-in one is kept off the list until you add it back)
            let control = self.btn(SharedString::from(format!("trust-rm-{i}")), tr("移除", "Remove"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                match builtin {
                    Some(id) => {
                        let st = &mut s.data.settings;
                        if !st.trust_off.iter().any(|x| x == id) {
                            st.trust_off.push(id.to_string());
                        }
                        s.data.save();
                        s.data.rebuild();
                    }
                    None => s.set_trusted(&exe, false),
                }
                cx.notify();
            }));
            table = table.child(
                div()
                    .id(ElementId::NamedInteger("trust".into(), i as u64))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(t.rule)
                    .child(if r.exe.is_empty() { icon("program", 22., t.dim).into_any_element() } else { self.badge(&r.exe, &r.name, 22.).into_any_element() })
                    .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(r.name.clone())).child(div().truncate().text_size(px(12.)).text_color(t.dim).child(what)))
                    .child(control),
            );
        }
        body.child(table)
    }
}
