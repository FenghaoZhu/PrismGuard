//! 规则: every program you set up, in one list.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::look::{FLARE, NET, c, icon};
use gpui::*;
use pg_core::Place;

impl Home {
    /// 规则: what you decided, by kind; each kind opens its list
    pub(crate) fn rules(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(14.));
        let apps = self.rule_list();
        let places = &self.data.settings.places;
        let cuts = &self.data.svc_blocks;
        if !self.q.is_empty() {
            let apps: Vec<&pg_core::AppRule> = apps.iter().filter(|r| self.hit(&[&r.name, &r.exe])).collect();
            let places: Vec<&Place> = places.iter().filter(|p| self.hit(&[&p.name, &p.path])).collect();
            let cuts: Vec<(usize, &crate::service::Block)> = cuts.iter().enumerate().filter(|(_, b)| self.hit(&[&b.path, &pg_win::describe(&b.path)])).collect();
            if !apps.is_empty() {
                body = body.child(self.section(tr("设置过的程序", "Programs you set up"), div())).child(self.table().children(apps.iter().enumerate().map(|(i, r)| self.rule_row(i, r, cx))));
            }
            if !places.is_empty() {
                body = body.child(self.section(tr("受保护的文件夹", "Protected folders"), div())).child(self.table().children(places.iter().enumerate().map(|(i, p)| self.place_row(i, p, cx))));
            }
            if !cuts.is_empty() {
                body = body.child(self.section(tr("全系统断网的程序", "Programs cut off the network"), div())).child(self.table().children(cuts.iter().map(|(i, b)| self.cutoff_row(*i, b, cx))));
            }
            if apps.is_empty() && places.is_empty() && cuts.is_empty() {
                body = body.child(self.not_found());
            }
            return body;
        }
        // the names; the count is on the right of the row
        let some = |v: Vec<String>, n: usize| if n == 0 { tr("还没有", "None yet") } else { format!("{}{}", v.join(tr("、", ", ").as_str()), if n > 3 { "…" } else { "" }) };
        let app_names: Vec<String> = apps.iter().take(3).map(|r| if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() }).collect();
        let place_names: Vec<String> = places.iter().take(3).map(|p| p.name.clone()).collect();
        let cut_names: Vec<String> = cuts.iter().take(3).map(|b| pg_win::describe(&b.path)).collect();
        body.child(
            self.table()
                .child(self.menu_row("m-rule-apps", "program", c(NET), tr("设置过的程序", "Programs you set up"), some(app_names, apps.len()), Some(self.count(apps.len().to_string())), Page::Sub(Sub::RuleApps), cx))
                .child(self.menu_row("m-rule-places", "folder", c(FLARE), tr("受保护的文件夹", "Protected folders"), some(place_names, places.len()), Some(self.count(places.len().to_string())), Page::Sub(Sub::Places), cx))
                .child(self.menu_row("m-rule-cuts", "net", c(NET), tr("全系统断网的程序", "Programs cut off the network"), some(cut_names, cuts.len()), Some(self.count(cuts.len().to_string())), Page::Sub(Sub::Cutoffs), cx)),
        )
    }

    /// Programs with any setting: in a container, always protected, with allowed folders, or masked
    fn rule_list(&self) -> Vec<pg_core::AppRule> {
        self.data.settings.apps.iter().filter(|r| r.contained || !r.grants.is_empty() || r.masked() || self.data.is_guarded(&r.exe)).cloned().collect()
    }

    fn rule_row(&self, i: usize, r: &pg_core::AppRule, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let name = if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() };
        let guarded = self.data.is_guarded(&r.exe);
        let mut what = vec![];
        if guarded {
            what.push(self.tr("始终受保护", "always protected"));
        }
        if r.contained {
            what.push(self.tr("关进容器", "in a container"));
        } else if !r.grants.is_empty() {
            what.push(self.tr("不关进容器（保留了允许的文件夹）", "not in a container (allowed folders kept)"));
        }
        if r.masked() {
            what.push(self.tr("戴着面具", "wears the mask"));
        }
        let (exe, n2, key) = (r.exe.clone(), name.clone(), r.exe.clone());
        let label = if guarded { self.tr("撤销 🛡", "Undo 🛡") } else { self.tr("撤销", "Undo") };
        div()
            .id(ElementId::NamedInteger("rule".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(self.badge(&r.exe, &name, 26.))
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(name)).child(div().text_size(px(12.)).text_color(t.dim).child(what.join(" · "))))
            .child(self.btn(format!("undo-{i}"), label, false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                // back to the default: not in a container, no mask, not always protected (that one through UAC)
                if guarded {
                    s.set_always(exe.clone(), n2.clone(), false, cx);
                }
                s.data.settings.apps.retain(|x| x.exe != exe);
                s.data.save();
                cx.notify();
            })))
            .child(icon("chevron", 16., t.faint))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(Page::App(key.clone()));
                cx.notify();
            }))
    }

    pub(crate) fn rule_apps(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.)).child(self.dimtext(self.tr("撤销即回到默认：不关进容器、不戴面具、不始终受保护。", "Undo returns a program to the default: no container, no mask, not always protected.")));
        let list: Vec<pg_core::AppRule> = self.rule_list().into_iter().filter(|r| self.hit(&[&r.name, &r.exe])).collect();
        if list.is_empty() {
            return body.child(if self.q.is_empty() { self.card().child(self.dimtext(self.tr("还没有。", "None yet."))) } else { self.not_found() });
        }
        body = body.child(self.table().id("rule-apps").role(Role::List).children(list.iter().enumerate().map(|(i, r)| self.rule_row(i, r, cx))));
        if list.iter().any(|r| self.data.is_guarded(&r.exe)) {
            body = body.child(self.shield_note());
        }
        body
    }
}
