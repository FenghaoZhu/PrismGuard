//! Choosing a program or a folder: from the Start menu, the running programs, a folder, or dropped on the window.

use crate::demo::sample_programs;
use crate::home::Home;
use crate::ui::look::{c, icon};
use gpui::*;
use gpui::prelude::FluentBuilder;
use std::time::Duration;

/// Where the program picker looks: PrismGuard's own list instead of Windows' file dialog (which reads every folder's
/// desktop.ini; see pg_win::pick)
#[derive(Clone, Copy, PartialEq)]
enum PickTab {
    StartMenu,
    Running,
    Browse,
}

pub(crate) struct Picker {
    /// Choosing a folder instead of a program
    folders: bool,
    tab: PickTab,
    /// Browsing: the folder shown; None: the places to start from
    dir: Option<std::path::PathBuf>,
    start_menu: Vec<pg_win::pick::Program>,
    running: Vec<pg_win::pick::Program>,
    then: std::rc::Rc<dyn Fn(&mut Home, String)>,
}

impl Home {
    /// Opens the program picker; `then` gets the chosen program's path
    pub(crate) fn pick_program(&mut self, then: impl Fn(&mut Home, String) + 'static, cx: &mut Context<Self>) {
        let (start_menu, running) = if self.data.demo { (sample_programs(), vec![]) } else { (pg_win::pick::start_menu(), pg_win::pick::running()) };
        self.open_picker(Picker { folders: false, tab: PickTab::StartMenu, dir: None, start_menu, running, then: std::rc::Rc::new(then) }, cx);
    }

    /// Opens the folder picker; `then` gets the chosen folder's path
    pub(crate) fn pick_folder(&mut self, then: impl Fn(&mut Home, String) + 'static, cx: &mut Context<Self>) {
        self.open_picker(Picker { folders: true, tab: PickTab::Browse, dir: None, start_menu: vec![], running: vec![], then: std::rc::Rc::new(then) }, cx);
    }

    fn open_picker(&mut self, p: Picker, cx: &mut Context<Self>) {
        self.picker = Some(p);
        self.closing = false;
        self.picker_n += 1;
        self.pick_search.update(cx, |f, cx| f.clear(cx));
        self.focus_pick = true;
        cx.notify();
    }

    /// Fades the picker out, then takes it away
    pub(crate) fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker.is_none() || self.closing {
            return;
        }
        self.closing = true;
        let n = self.picker_n;
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(170)).await;
            let _ = this.update(cx, |s, cx| {
                if s.closing && s.picker_n == n {
                    s.picker = None;
                    s.closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The picker's choice: closes it and hands the path on
    pub(crate) fn picked(&mut self, path: String, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        if let Some(then) = self.picker.as_ref().map(|p| p.then.clone()) {
            then(self, path);
        }
        self.close_picker(cx);
        cx.notify();
    }

    /// Something dragged onto the window: a program (or a shortcut to one), or a folder, for the open picker
    pub(crate) fn dropped(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(folders) = self.picker.as_ref().map(|p| p.folders) else { return };
        for p in paths.paths() {
            let s = p.to_string_lossy().into_owned();
            let lower = s.to_lowercase();
            let chosen = if folders {
                p.is_dir().then_some(s)
            } else if lower.ends_with(".exe") {
                Some(s)
            } else if lower.ends_with(".lnk") {
                // read as a file: the shell isn't asked
                pg_win::pick::lnk_target(p).filter(|t| t.to_lowercase().ends_with(".exe"))
            } else {
                None
            };
            if let Some(c) = chosen {
                return self.picked(c, cx);
            }
        }
        self.note = Some(if folders { self.tr("拖入的不是文件夹。", "That isn't a folder.") } else { self.tr("拖入的不是程序（.exe）或其快捷方式。", "That isn't a program (.exe) or a shortcut to one.") });
        cx.notify();
    }

    /// One row of the picker: an icon, a name and a path
    fn pick_row(&self, id: SharedString, exe: Option<&str>, name: &str, path: &str) -> Stateful<Div> {
        let t = self.t;
        let lead = match exe {
            Some(e) => self.badge(e, name, 24.),
            None => div().size(px(24.)).flex_none().flex().items_center().justify_center().child(icon("folder", 18., t.dim)).into_any_element(),
        };
        div()
            .id(ElementId::Name(id))
            .role(Role::ListItem)
            .aria_label(name.to_string())
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(8.))
            .border_b_1()
            .border_color(t.rule)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(lead)
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(name.to_string())).when(!path.is_empty(), |d| d.child(div().text_color(t.faint).text_size(px(12.)).truncate().child(path.to_string()))))
    }

    pub(crate) fn picker_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.picker.as_ref()?;
        let t = self.t;
        let q = self.pick_search.read(cx).query();
        let hit = |texts: &[&str]| q.is_empty() || texts.iter().any(|s| s.to_lowercase().contains(&q));
        let title = if p.folders { self.tr("选择文件夹", "Choose a folder") } else { self.tr("选择程序", "Choose a program") };
        let mut tabs = div().flex().gap(px(6.)).p(px(3.)).rounded(px(10.)).bg(crate::ui::look::w(0.04)).border_1().border_color(crate::ui::look::w(0.06));
        if !p.folders {
            for (tab, zh, en) in [(PickTab::StartMenu, "开始菜单", "Start menu"), (PickTab::Running, "正在运行", "Running"), (PickTab::Browse, "浏览文件夹", "Browse folders")] {
                let on = p.tab == tab;
                tabs = tabs.child(
                    div()
                        .id(ElementId::Name(format!("pick-tab-{en}").into()))
                        .role(Role::Tab)
                        .aria_label(self.tr(zh, en))
                        .px(px(14.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .when(on, |d| d.bg(t.accent.opacity(0.18)).text_color(t.accent).shadow(vec![BoxShadow { color: t.accent.opacity(0.18), offset: point(px(0.), px(2.)), blur_radius: px(8.), spread_radius: px(0.), inset: false }]))
                        .when(!on, |d| d.text_color(t.dim).hover(|s| s.bg(t.hover).text_color(t.text)))
                        .child(self.tr(zh, en))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            if let Some(p) = s.picker.as_mut() {
                                p.tab = tab;
                                if tab == PickTab::Running && !s.data.demo {
                                    p.running = pg_win::pick::running();
                                }
                            }
                            cx.notify();
                        })),
                );
            }
        }
        let mut list = div().id("pick-list").role(Role::List).flex().flex_col().flex_1().min_h(px(0.)).overflow_y_scroll();
        let mut empty = None;
        let mut found = 0;
        match (p.tab, &p.dir) {
            (PickTab::StartMenu | PickTab::Running, _) => {
                // while searching, both the Start menu and the running programs are searched
                let mut progs: Vec<&pg_win::pick::Program> = if q.is_empty() {
                    if p.tab == PickTab::StartMenu { p.start_menu.iter().collect() } else { p.running.iter().collect() }
                } else {
                    let mut v: Vec<&pg_win::pick::Program> = p.start_menu.iter().filter(|g| hit(&[&g.name, &g.exe])).collect();
                    for g in p.running.iter().filter(|g| hit(&[&g.name, &g.exe])) {
                        if !v.iter().any(|x| x.exe.eq_ignore_ascii_case(&g.exe)) {
                            v.push(g);
                        }
                    }
                    v
                };
                progs.truncate(400);
                found = progs.len();
                if progs.is_empty() {
                    empty = Some(if !q.is_empty() {
                        self.tr("没有找到。换个词、在“浏览文件夹”中找，或把程序拖到这里。", "Nothing found. Try other words, look in Browse folders, or drag the program here.")
                    } else if p.tab == PickTab::StartMenu {
                        self.tr("开始菜单中没有程序。", "No programs in the Start menu.")
                    } else {
                        self.tr("没有正在运行的程序。", "No running programs.")
                    });
                }
                for (i, g) in progs.iter().enumerate() {
                    let exe = g.exe.clone();
                    list = list.child(self.pick_row(format!("pick-{i}").into(), Some(&g.exe), &g.name, &g.exe).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.picked(exe.clone(), cx))));
                }
            }
            (PickTab::Browse, None) => {
                for (i, d) in pg_win::pick::places().into_iter().enumerate() {
                    let path = d.to_string_lossy().into_owned();
                    if !hit(&[&path]) {
                        continue;
                    }
                    found += 1;
                    list = list.child(self.pick_row(format!("place-{i}").into(), None, &path, "").on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        if let Some(p) = s.picker.as_mut() {
                            p.dir = Some(d.clone());
                        }
                        s.pick_search.update(cx, |f, cx| f.clear(cx));
                        cx.notify();
                    })));
                }
            }
            (PickTab::Browse, Some(dir)) => {
                let up = dir.parent().map(|d| d.to_path_buf());
                list = list.child(self.pick_row("pick-up".into(), None, &self.tr("上一层", "Up one level"), "").on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    if let Some(p) = s.picker.as_mut() {
                        p.dir = up.clone();
                    }
                    s.pick_search.update(cx, |f, cx| f.clear(cx));
                    cx.notify();
                })));
                let (dirs, files) = pg_win::pick::list(dir);
                for (i, d) in dirs.into_iter().enumerate() {
                    let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if !hit(&[&name]) {
                        continue;
                    }
                    found += 1;
                    list = list.child(self.pick_row(format!("dir-{i}").into(), None, &name, "").on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                        if let Some(p) = s.picker.as_mut() {
                            p.dir = Some(d.clone());
                        }
                        s.pick_search.update(cx, |f, cx| f.clear(cx));
                        cx.notify();
                    })));
                }
                if !p.folders {
                    for (i, f) in files.into_iter().filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).enumerate() {
                        let (path, name) = (f.to_string_lossy().into_owned(), f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                        if !hit(&[&name]) {
                            continue;
                        }
                        found += 1;
                        let exe = path.clone();
                        list = list.child(self.pick_row(format!("file-{i}").into(), Some(&path), &name, "").on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.picked(exe.clone(), cx))));
                    }
                }
                if found == 0 && !q.is_empty() {
                    empty = Some(self.tr("此文件夹中没有找到。", "Nothing found in this folder."));
                }
            }
        }
        if let Some(e) = empty {
            list = list.child(div().p(px(18.)).text_color(t.dim).child(e));
        }
        // the list fades in when the tab or the folder changes
        let list_key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (p.tab as u8, &p.dir, self.picker_n).hash(&mut h);
            h.finish()
        };
        let list = div().flex_1().min_h(px(0.)).flex().flex_col().child(list).with_animation(ElementId::NamedInteger("pick-list-in".into(), list_key), Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()), |d, k| d.opacity(k).mt(px(6. * (1. - k))));
        let mut foot = div().flex().items_center().gap(px(10.)).child(div().flex_1().text_color(t.faint).text_size(px(12.)).child(if p.folders {
            self.tr("或把文件夹拖到这里。", "Or drag a folder here.")
        } else {
            self.tr("或把程序或其快捷方式拖到这里。", "Or drag a program or its shortcut here.")
        }));
        if p.folders
            && let Some(d) = p.dir.clone()
        {
            let label = self.tr("选择此文件夹", "Choose this folder");
            foot = foot.child(self.btn("pick-this", label, true).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.picked(d.to_string_lossy().into_owned(), cx))));
        }
        let shown = match (&p.dir, p.tab) {
            (Some(d), PickTab::Browse) => d.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        let close = self.btn("pick-close", self.tr("取消", "Cancel"), false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.close_picker(cx)));
        let focused = self.pick_search.read(cx).focus.is_focused(window);
        let count = (!q.is_empty()).then(|| self.chip(self.tr(&format!("找到 {found} 个"), &format!("{found} found")), t.accent));
        let panel = div()
            .id("picker")
            .role(Role::Dialog)
            .aria_label(title.clone())
            .relative()
            .w(px(740.))
            .h(px(580.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(20.))
            .rounded(px(18.))
            .bg(linear_gradient(180., linear_color_stop(c(0x20212C).opacity(0.985), 0.), linear_color_stop(t.sheet, 1.)))
            .border_1()
            .border_color(crate::ui::look::w(0.12))
            .shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.55), offset: point(px(0.), px(24.)), blur_radius: px(60.), spread_radius: px(-10.), inset: false }])
            .occlude()
            // a click inside the panel is not a click on the shade around it, and leaves the keyboard in its search box
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(div().flex().items_center().gap(px(12.)).child(div().flex_1().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(close))
            .child(div().flex().items_center().gap(px(12.)).child(self.search_box("pick-search", &self.pick_search.clone(), focused, 300., cx)).children(count).child(div().flex_1()).child(tabs))
            .when(!shown.is_empty(), |d| d.child(div().text_color(t.dim).text_size(px(12.)).truncate().child(shown)))
            .child(div().flex_1().min_h(px(0.)).flex().flex_col().rounded(px(12.)).bg(crate::ui::look::w(0.025)).border_1().border_color(t.line).overflow_hidden().child(list))
            .child(foot);
        // in: the shade darkens and the panel rises into place; out: the reverse, then it is taken away
        let (key, out) = if self.closing { ("picker-out", true) } else { ("picker-in", false) };
        let anim = Animation::new(Duration::from_millis(if out { 170 } else { 260 })).with_easing(ease_out_quint());
        let shade = div()
            .id("picker-shade")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(0x05060B).opacity(0.62))
            .occlude()
            .child(panel)
            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.close_picker(cx)))
            .with_animation(ElementId::NamedInteger(key.into(), self.picker_n), anim, move |d, k| {
                let v = if out { 1. - k } else { k };
                d.opacity(v).pt(px(18. * (1. - v)))
            });
        Some(shade.into_any_element())
    }
}
