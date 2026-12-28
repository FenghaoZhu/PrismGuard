//! The protected folders: who used their files, and adding or removing one.

use crate::data::sums::AppSum;
use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::charts::{ACTION, day_name, num};
use crate::ui::kit::tone;
use crate::ui::look::{FLARE, GOOD, NET, c, icon, w};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Kind, Outcome, Place};

impl Home {
    /// Programs that touched files of a place in the last 7 days, files by name, and attempts stopped there
    fn place_activity(&self, name: &str) -> (usize, usize, u32) {
        let (mut apps, mut files, mut refused) = (0, 0, 0);
        for a in &self.data.apps {
            let named: std::collections::BTreeSet<&String> = a.files.iter().filter(|((_, p), _)| p == name).flat_map(|(_, s)| s.files.iter()).collect();
            if a.files.keys().any(|(_, p)| p == name) {
                apps += 1;
                files += named.len();
            }
            refused += a.blocked.get(&(Kind::Open, name.to_string())).copied().unwrap_or(0);
        }
        (apps, files, refused)
    }

    /// One protected folder: its name, where it is, what happened there; opens what happened there
    pub(crate) fn place_row(&self, i: usize, p: &Place, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let path = p.path.clone();
        let running = self.data.svc == crate::service::State::Running;
        let watched = self.data.svc_places.iter().any(|x| x.path == p.path);
        let mut path_line = vec![self.nice(&p.path)];
        if running && !self.data.demo {
            if watched {
                path_line.push(self.tr("照明弹服务在记录", "recorded by the Flare service"));
            } else if self.data.svc_refused.iter().any(|x| Place::new("", x).path == p.path) {
                path_line.push(self.tr("没能加入这个文件夹", "This folder couldn't be added"));
            }
        }
        let (apps, files, refused) = self.place_activity(&p.name);
        let mut act = vec![if apps == 0 { self.tr("最近 7 天没有程序动过", "untouched in the last 7 days") } else { self.tr(&format!("{apps} 个程序动过 {files} 个文件"), &format!("{apps} programs touched {files} files")) }];
        if refused > 0 {
            act.push(self.tr(&format!("拦下 {refused} 次"), &format!("{refused} stopped")));
        }
        let act = act.join(" · ");
        let (p2, open) = (path.clone(), Page::Sub(Sub::Place(path.clone())));
        div()
            .id(ElementId::NamedInteger("place".into(), i as u64))
            .role(Role::ListItem)
            .aria_label(p.name.clone())
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(icon("folder", 18., c(FLARE)))
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(p.name.clone())).child(div().text_size(px(12.)).text_color(t.dim).truncate().child(path_line.join(" · "))))
            .child(div().flex_none().text_size(px(12.)).text_color(if apps > 0 || refused > 0 { t.text } else { t.faint }).child(act))
            .child(self.btn(format!("rm-place-{i}"), self.tr("移除", "Remove"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                s.remove_place(&p2, cx);
                cx.notify();
            })))
            .child(icon("chevron", 16., t.faint))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open(open.clone());
                cx.notify();
            }))
    }

    fn remove_place(&mut self, path: &str, cx: &mut Context<Self>) {
        let watched = self.data.svc_places.iter().any(|x| x.path == path);
        self.data.settings.places.retain(|x| x.path != path);
        self.data.save();
        if watched {
            self.unwatch(vec![path.to_string()], cx);
        }
    }

    /// Whether the files of the protected folders are recorded now, and the buttons that change that
    fn places_service(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let running = self.data.svc == crate::service::State::Running;
        if running {
            return self.banner(tr("照明弹服务正在记录这些文件夹里文件的打开、修改和删除。", "The Flare service is recording files opened, changed or deleted in these folders."), c(GOOD));
        }
        let what = if self.data.svc_info.state == pg_win::svc::Svc::Absent {
            tr("照明弹服务没有安装：不记录这些文件夹里的文件（拦截网照样对它们关着）。", "The Flare service isn't installed: files in these folders aren't recorded (Net still keeps them closed).")
        } else {
            tr("照明弹服务已安装但没在运行：现在不记录这些文件夹里的文件。", "The Flare service is installed but not running: files in these folders aren't recorded now.")
        };
        div().flex().items_center().gap(px(12.)).child(self.banner(what, tone(Outcome::Seen)).flex_1()).child(self.svc_buttons(cx))
    }

    pub(crate) fn places_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        // the list first; a service that isn't recording is above it (it needs doing), the explanation below it
        let running = self.data.svc == crate::service::State::Running;
        let purposes = self.card()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("这些文件夹的用处", "What these folders do")))
            .child(div().flex().items_start().gap(px(10.)).child(icon("flare", 16., c(FLARE))).child(div().flex_1().child(tr("照明弹：记下谁动了这些文件夹里的文件。", "Flare: records who touched files in these folders."))))
            .child(div().flex().items_start().gap(px(10.)).child(icon("net", 16., c(NET))).child(div().flex_1().child(tr("拦截网：容器里的程序碰不到这些文件夹。", "Net: programs in a container can't touch these folders."))));
        if !running {
            body = body.child(self.places_service(cx));
        }
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(self.icon_btn("add-place", "plus", tr("添加文件夹", "Add a folder"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                s.pick_folder(
                    |s, path| {
                        let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                        let p = Place::new(&name, &path);
                        if !s.data.settings.places.iter().any(|x| x.path == p.path) {
                            s.data.settings.places.push(p);
                        }
                        s.data.save();
                    },
                    cx,
                );
                cx.notify();
            })))
            .child(self.btn("usual-places", tr("加入常用位置", "Add the usual folders"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                let zh = s.zh();
                for (n, p) in crate::sys::usual_places(zh) {
                    let p = Place::new(&n, &p.to_string_lossy());
                    if !s.data.settings.places.iter().any(|x| x.path == p.path) {
                        s.data.settings.places.push(p);
                    }
                }
                s.data.save();
                cx.notify();
            })));
        let list: Vec<&Place> = self.data.settings.places.iter().filter(|p| self.hit(&[&p.name, &p.path])).collect();
        body = body.child(self.section(tr(&format!("受保护的文件夹（{} 个）", self.data.settings.places.len()), &format!("Protected folders ({})", self.data.settings.places.len())), buttons));
        let mut table = self.table().id("places").role(Role::List);
        if self.data.settings.places.is_empty() {
            table = table.child(div().p(px(16.)).child(self.dimtext(tr("还没有。点“添加文件夹”或“加入常用位置”。", "None yet. Click \"Add a folder\" or \"Add the usual folders\"."))));
        } else if list.is_empty() {
            table = table.child(div().p(px(16.)).child(self.dimtext(tr("没有找到。", "Nothing found."))));
        }
        for (i, p) in list.iter().enumerate() {
            table = table.child(self.place_row(i, p, cx));
        }
        // still watched by the service, though no longer a protected folder (the confirmation was not given)
        for (i, p) in self.data.svc_places.iter().filter(|x| !self.data.settings.places.iter().any(|y| y.path == x.path)).enumerate() {
            let path = p.path.clone();
            table = table.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(9.))
                    .border_b_1()
                    .border_color(t.rule)
                    .child(icon("folder", 18., t.faint))
                    .child(div().flex_1().min_w(px(0.)).child(div().text_color(t.dim).truncate().child(p.name.clone())).child(div().text_size(px(12.)).text_color(t.dim).child(tr(&format!("{} · 已不受保护，但照明弹服务还在记录", self.nice(&p.path)), &format!("{} · no longer protected, but the Flare service still records it", self.nice(&p.path))))))
                    .child(self.btn(format!("rm-svc-place-{i}"), tr("停止记录 🛡", "Stop recording 🛡"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.unwatch(vec![path.clone()], cx);
                        cx.notify();
                    }))),
            );
        }
        body = body.child(table);
        body.child(self.dimtext(tr("子文件夹可以单独允许给某个程序。", "A folder inside can be allowed to one program on its own.")))
            .child(purposes)
            .when(running, |b| b.child(self.places_service(cx)))
    }

    pub(crate) fn place_page(&self, path: &str, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let Some(place) = self.data.settings.places.iter().find(|p| p.path == path).cloned() else {
            return body.child(self.card().child(self.dimtext(tr("这个文件夹已不受保护。", "This folder is no longer protected."))));
        };
        let name = place.name.clone();
        let p2 = path.to_string();
        body = body.child(
            self.card().child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(icon("folder", 20., c(FLARE)))
                    .child(div().flex_1().min_w(px(0.)).child(self.nice(path)))
                    .child(self.btn("rm-this-place", tr("不再保护", "Stop protecting"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        s.remove_place(&p2, cx);
                        s.back();
                        cx.notify();
                    }))),
            ),
        );
        let running = self.data.svc == crate::service::State::Running || self.data.demo;
        if !running {
            body = body.child(self.places_service(cx));
        }
        if self.q.is_empty() {
            body = body.children(self.place_chart(&name, cx));
        }
        let touched: Vec<&AppSum> = self.data.apps.iter().filter(|a| a.files.keys().any(|(_, p)| *p == name) && self.hit(&[&a.name, &a.exe])).collect();
        body = body.child(self.section(tr(&format!("最近 7 天动过这里文件的程序（{} 个）", touched.len()), &format!("Programs that touched files here in the last 7 days ({})", touched.len())), div()));
        if touched.is_empty() {
            body = body.child(self.card().child(self.dimtext(if !self.q.is_empty() { tr("没有找到。", "Nothing found.") } else if running { tr("最近 7 天没有程序动过这里的文件。", "No program touched files here in the last 7 days.") } else { tr("服务没在运行时不记这里的文件。", "Files here aren't recorded while the service isn't running.") })));
        } else {
            let mut table = self.table().id("place-apps").role(Role::List);
            for (i, a) in touched.iter().enumerate() {
                let to = Page::Sub(Sub::Files(a.key.clone(), name.clone()));
                table = table.child(
                    div()
                        .id(ElementId::NamedInteger("place-app".into(), i as u64))
                        .role(Role::ListItem)
                        .aria_label(a.name.clone())
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(10.))
                        .border_b_1()
                        .border_color(t.rule)
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .child(self.badge(&a.exe, &a.name, 26.))
                        .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(a.name.clone())).child(div().text_size(px(12.)).text_color(t.dim).child(self.files_words(a, &name))))
                        .child(icon("chevron", 16., t.faint))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.open(to.clone());
                            cx.notify();
                        })),
                );
            }
            body = body.child(table);
        }
        let refused: Vec<(&AppSum, u32)> = self.data.apps.iter().filter_map(|a| a.blocked.get(&(Kind::Open, name.clone())).map(|n| (a, *n))).collect();
        if !refused.is_empty() {
            body = body.child(self.section(tr("被拦下的（容器里的程序）", "Stopped (programs in a container)"), div()));
            let mut table = self.table();
            for (i, (a, n)) in refused.iter().enumerate() {
                let key = a.key.clone();
                table = table.child(
                    div()
                        .id(ElementId::NamedInteger("place-refused".into(), i as u64))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(10.))
                        .border_b_1()
                        .border_color(t.rule)
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .child(self.badge(&a.exe, &a.name, 26.))
                        .child(div().flex_1().child(a.name.clone()))
                        .child(div().text_color(tone(Outcome::Blocked)).text_size(px(12.)).child(tr(&format!("拦下 {n} 次"), &format!("stopped {n}×"))))
                        .child(icon("chevron", 16., t.faint))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.open(Page::App(key.clone()));
                            cx.notify();
                        })),
                );
            }
            body = body.child(table);
        }
        body
    }

    /// The protected folders as a row (Net's page; they are Flare's and Net's both)
    pub(crate) fn places_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let places = &self.data.settings.places;
        let names: Vec<&str> = places.iter().take(4).map(|p| p.name.as_str()).collect();
        let etc = if places.len() > 4 { "…" } else { "" };
        let (zh_names, en_names) = (format!("{}{etc}", names.join("、")), format!("{}{etc}", names.join(pg_core::i18n::sep())));
        let what = if places.is_empty() {
            self.tr("还没有。容器里的程序碰不到这些文件夹；照明弹只记这些文件夹里的文件", "None yet. Programs in a container can't touch these; Flare records files only in these")
        } else {
            self.tr(&format!("{zh_names} · 容器里的程序碰不到；照明弹只记这些文件夹里的文件"), &format!("{en_names} · closed to programs in a container; Flare records files only in these"))
        };
        self.menu_row("m-net-places", "folder", c(FLARE), self.tr("受保护的文件夹", "Protected folders"), what, Some(self.count(places.len().to_string())), Page::Sub(Sub::Places), cx)
    }

    /// A protected folder's last 7 days: its files opened, changed and deleted each day, and by which programs
    fn place_chart(&self, name: &str, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.t;
        let tr = |z: &str, e: &str| self.tr(z, e);
        let days = self.data.place_days.get(name).copied().unwrap_or_default();
        let total: u32 = days.iter().flatten().sum();
        if total == 0 {
            return None;
        }
        let acts = [tr("打开", "opened"), tr("修改", "changed"), tr("删除", "deleted")];
        let sums: [u32; 3] = std::array::from_fn(|a| days.iter().map(|d| d[a]).sum());
        let legend = div().flex().gap(px(14.)).text_size(px(12.)).text_color(t.dim).children((0..3).filter(|&a| sums[a] > 0).map(|a| div().flex().items_center().gap(px(6.)).child(div().size(px(10.)).rounded(px(3.)).bg(c(ACTION[a]))).child(format!("{} {}", acts[a], num(sums[a])))));
        let dmax = days.iter().map(|d| d.iter().sum::<u32>()).max().unwrap_or(0).max(1);
        let key = format!("place-{name}");
        let bars = div().flex().flex_col().gap(px(6.)).child(
            div().h(px(96.)).flex().items_end().gap(px(8.)).children((0..7).map(|d| {
                let day = days[d];
                let sum: u32 = day.iter().sum();
                let h = self.tw(format!("{key}-day-{d}"), sum as f32 / dmax as f32, true);
                let dn = day_name(self.data.today - 6 + d as i64, self.data.today);
                let label = self.labeled(&dn, &if sum == 0 { tr("没有", "nothing") } else { (0..3).filter(|&a| day[a] > 0).map(|a| format!("{} {}", acts[a], num(day[a]))).collect::<Vec<_>>().join(" · ") });
                // deleted on top: the gravest thing is seen first
                let order: Vec<usize> = (0..3).rev().filter(|&a| day[a] > 0).collect();
                let col_div = div().w_full().h(relative(if sum == 0 { 0. } else { h.max(0.03) })).flex().flex_col().gap(px(2.)).children(order.iter().enumerate().map(|(j, &a)| {
                    let mut piece = div().w_full().bg(c(ACTION[a])).flex_basis(px(0.));
                    piece.style().flex_grow = Some(day[a] as f32);
                    piece.style().min_size.height = Some(px(2.).into());
                    if j == 0 { piece.rounded_t(px(3.)) } else { piece }
                }));
                div().id(ElementId::NamedInteger(key.clone().into(), d as u64)).flex_1().h_full().flex().justify_center().child(div().w(relative(0.56)).h_full().flex().flex_col().justify_end().child(if sum == 0 { div().w_full().h(px(2.)).bg(w(0.08)) } else { col_div })).tooltip(self.tip(label))
            })),
        ).child(div().flex().gap(px(8.)).text_size(px(11.)).text_color(t.faint).children((0..7).map(|d| div().flex_1().text_center().child(day_name(self.data.today - 6 + d as i64, self.data.today)))));
        // the programs, each a bar of its three kinds
        let by = self.data.place_progs.get(name);
        let mut progs: Vec<(&crate::data::sums::AppSum, [u32; 3])> = self.data.apps.iter().filter_map(|a| Some((a, *by?.get(&a.key)?))).collect();
        progs.sort_by_key(|(_, n)| std::cmp::Reverse(n.iter().sum::<u32>()));
        progs.truncate(6);
        let pmax = progs.first().map_or(1, |(_, n)| n.iter().sum::<u32>()).max(1);
        let rows = div().flex().flex_col().gap(px(4.)).children(progs.iter().enumerate().map(|(i, (a, n))| {
            let sum: u32 = n.iter().sum();
            let wv = self.tw(format!("{key}-prog-{}", a.key), sum as f32 / pmax as f32, true);
            let to = Page::Sub(Sub::Files(a.key.clone(), name.to_string()));
            let parts: Vec<usize> = (0..3).filter(|&k| n[k] > 0).collect();
            let last = parts.len().saturating_sub(1);
            let bar = div().w(relative(wv.max(0.03))).h(px(10.)).flex().gap(px(2.)).children(parts.iter().enumerate().map(|(j, &k)| {
                let mut piece = div().h_full().bg(c(ACTION[k])).flex_basis(px(0.));
                piece.style().flex_grow = Some(n[k] as f32);
                piece.style().min_size.width = Some(px(2.).into());
                let piece = if j == 0 { piece.rounded_l(px(3.)) } else { piece };
                if j == last { piece.rounded_r(px(3.)) } else { piece }
            }));
            div()
                .id(ElementId::NamedInteger(format!("{key}-prog").into(), i as u64))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(6.))
                .py(px(3.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(w(0.05)))
                .child(self.badge(&a.exe, &a.name, 20.))
                .child(div().w(px(130.)).flex_none().truncate().child(a.name.clone()))
                .child(div().flex_1().child(bar))
                .child(div().w(px(56.)).flex_none().text_right().text_color(t.dim).child(num(sum)))
                .tooltip(self.tip(self.labeled(&a.name, &parts.iter().map(|&k| format!("{} {}", acts[k], num(n[k]))).collect::<Vec<_>>().join(" · "))))
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.open(to.clone());
                    cx.notify();
                }))
        }));
        let note = (self.data.stats.own_week > 0).then(|| self.dimtext(tr(&format!("未计入聊天程序读写自己聊天记录的 {} 次（见各程序的页面）。", num(self.data.stats.own_week)), &format!("Not counted: chat programs using their own chat records ({}×); see each program's page.", num(self.data.stats.own_week)))));
        Some(
            self.card()
                .child(div().flex().items_center().child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tr(&format!("最近 7 天，这里的文件被动了 {} 次", num(total)), &format!("Files here were used {} times in the last 7 days", num(total))))).child(legend))
                .child(div().flex().gap(px(28.)).child(div().w(px(330.)).flex_none().child(bars)).child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(t.dim).child(tr("动得最多的程序", "Programs using it most"))).child(rows)))
                .children(note),
        )
    }
}
