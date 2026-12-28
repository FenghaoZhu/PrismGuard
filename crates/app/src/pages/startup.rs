//! Programs that start with Windows, in four groups, and switching them off.

use crate::home::Home;
use crate::nav::{Page, Sub};
use crate::ui::look::{FLARE, c};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::is_system;

/// How a program that starts by itself is called: the program's own description, else the entry's name without the
/// task's folder or the shortcut's ".lnk"
fn startup_name(a: &pg_win::Autostart) -> String {
    if std::path::Path::new(&a.exe).exists() {
        return pg_win::describe(&a.exe);
    }
    let n = a.name.rsplit('\\').next().unwrap_or(&a.name);
    n.strip_suffix(".lnk").or_else(|| n.strip_suffix(".LNK")).unwrap_or(n).to_string()
}

/// Which of the four groups a program that starts by itself is shown in
fn group_of(s: pg_win::Source) -> u8 {
    use pg_win::Source::*;
    match s {
        RunUser | RunMachine => 0,
        StartupUser | StartupAll => 1,
        Task => 2,
        Service => 3,
    }
}

const GROUP_ICONS: [&str; 4] = ["bolt", "folder", "task", "gear"];

impl Home {
    /// Where a program that starts by itself is set, in the language of the settings
    fn source_label(&self, s: pg_win::Source) -> String {
        s.label()
    }

    /// When a scheduled task runs, as a whole text in the language of the settings. pg_win writes it as
    /// "中文\tEnglish" made of up to three trigger kinds (at sign-in, at start-up, on a schedule or other condition);
    /// the kinds are read from its English half. Empty when it isn't a task; a half pg_win words otherwise is shown
    /// as it is, Chinese or English.
    fn task_when(&self, when: &str) -> String {
        let en = when.split('\t').nth(1).unwrap_or("");
        match (en.contains("sign-in"), en.contains("start-up"), en.contains("schedule")) {
            (true, false, false) => self.tr("登录时", "at sign-in"),
            (false, true, false) => self.tr("开机时", "at start-up"),
            (false, false, true) => self.tr("定时或其他条件", "on a schedule or other condition"),
            (true, true, false) => self.tr("登录时、开机时", "at sign-in, at start-up"),
            (true, false, true) => self.tr("登录时、定时或其他条件", "at sign-in, on a schedule or other condition"),
            (false, true, true) => self.tr("开机时、定时或其他条件", "at start-up, on a schedule or other condition"),
            (true, true, true) => self.tr("登录时、开机时、定时或其他条件", "at sign-in, at start-up, on a schedule or other condition"),
            (false, false, false) => when.split('\t').nth(if self.zh() { 0 } else { 1 }).unwrap_or("").to_string(),
        }
    }

    /// One program that starts by itself, with its switch
    pub(crate) fn startup_row(&self, a: &pg_win::Autostart, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.t;
        let name = startup_name(a);
        let (source, when) = (self.source_label(a.source), self.task_when(&a.when));
        let sub = if when.is_empty() { source } else { format!("{source} · {when}") };
        let id = a.id();
        let busy = self.busy.contains(&id);
        let admin = pg_win::startup::needs_admin(a);
        let label = match (busy, a.enabled) {
            (true, _) => self.tr("等你确认…", "Waiting for you to confirm…"),
            (_, true) if admin => self.tr("自动启动 🛡", "Starts 🛡"),
            (_, true) => self.tr("自动启动", "Starts"),
            (_, false) if admin => self.tr("已关闭 🛡", "Off 🛡"),
            (_, false) => self.tr("已关闭", "Off"),
        };
        let a2 = a.clone();
        let on = a.enabled;
        div()
            .id(ElementId::Name(SharedString::from(format!("auto-{id}"))))
            .role(Role::ListItem)
            .aria_label(format!("{name} · {sub}"))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(9.))
            .border_b_1()
            .border_color(t.rule)
            .hover(|d| d.bg(t.hover))
            .child(self.badge(&a.exe, &name, 26.))
            .child(div().flex_1().min_w(px(0.)).child(div().truncate().text_color(if on { t.text } else { t.dim }).child(name)).child(div().text_color(t.faint).text_size(px(12.)).truncate().child(sub)))
            .child(self.mini_switch(format!("auto-sw-{id}"), label, on, c(FLARE)).when(busy, |d| d.opacity(0.6)).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                s.set_startup(a2.clone(), !on, cx);
            })))
    }

    /// Turns a program that starts by itself on or off: your own Run-key and Startup-folder entries at once, as Task
    /// Manager does; everyone's entries and services through UAC; a task at once if your account may change it,
    /// otherwise through UAC
    fn set_startup(&mut self, a: pg_win::Autostart, on: bool, cx: &mut Context<Self>) {
        use pg_win::Source;
        let id = a.id();
        if self.busy.contains(&id) {
            return;
        }
        if self.data.demo {
            if let Some(x) = self.autostart.iter_mut().find(|x| x.id() == id) {
                x.enabled = on;
            }
            cx.notify();
            return;
        }
        let name = startup_name(&a);
        let done = if on { self.tr(&format!("{name} 已恢复自动启动。"), &format!("{name} will start by itself again.")) } else { self.tr(&format!("{name} 不再自动启动（条目保留，可随时重新打开）。"), &format!("{name} no longer starts by itself (the entry stays and can be turned back on).")) };
        let direct = match a.source {
            Source::RunUser | Source::StartupUser => Some(pg_win::startup::set_approved(&a, on)),
            Source::Task => match pg_win::startup::set_task(&a.name, on) {
                Err(e) if e == "denied" => None,
                r => Some(r),
            },
            _ => None,
        };
        if let Some(r) = direct {
            self.note = Some(match r {
                Ok(()) => done,
                Err(e) => self.tr(&format!("未更改：{e}"), &format!("Not changed: {e}")),
            });
            self.rescan();
            cx.notify();
            return;
        }
        let words: Vec<String> = match a.source {
            Source::Service => vec!["service-start".into(), a.key.clone(), if on { "auto" } else { "manual" }.into()],
            Source::Task => vec!["task".into(), a.name.clone(), if on { "on" } else { "off" }.into()],
            _ => vec!["startup-machine".into(), a.key.clone(), a.name.clone(), if on { "on" } else { "off" }.into()],
        };
        self.busy.insert(id.clone());
        self.note = Some(self.tr("此项对所有用户生效，需要管理员在 UAC 窗口中确认。", "This entry applies to every user: an administrator must confirm in the UAC window."));
        cx.notify();
        let service = (a.source == Source::Service).then(|| a.key.clone());
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            let r = cx.background_executor().spawn(async move { crate::service::apply_why(&words) }).await;
            let _ = this.update(cx, |s, cx| {
                s.busy.remove(&id);
                s.note = Some(match &r {
                    Ok(()) => done,
                    Err(w) if w == "UAC" => s.tr("没有改：没有确认。", "Nothing changed: not confirmed."),
                    Err(w) => s.tr(&format!("未更改：{w}"), &format!("Not changed: {w}")),
                });
                if r.is_ok()
                    && let Some(n) = &service
                {
                    s.data.set_service_off(n, !on);
                }
                s.rescan();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn group_name(&self, g: u8) -> (String, String, String) {
        let tr = |z: &str, e: &str| self.tr(z, e);
        match g {
            0 => (
                tr("登录后启动", "Starts when you sign in"),
                tr("登录后马上运行", "Run when you sign in"),
                tr("登录后马上运行。“只对你”的可直接关；“所有用户”的要管理员同意。", "Run when you sign in. Those for you alone switch off at once; those for all users need an administrator."),
            ),
            1 => (tr("启动文件夹", "Startup folders"), tr("“启动”文件夹里的快捷方式", "Shortcuts in the Startup folders"), tr("登录后自动运行的快捷方式。", "Shortcuts that run when you sign in.")),
            2 => (tr("计划任务", "Scheduled tasks"), tr("在登录时、按时间或其他条件下运行", "Run at sign-in, on a schedule or on other conditions"), tr("按时间或条件自动运行，多是更新程序。", "Run on a schedule or condition, mostly updaters.")),
            _ => (tr("服务", "Services"), tr("开机就在后台运行，不用登录", "Run in the background from start-up, without sign-in"), tr("开机就在后台运行。关掉后，需要它的程序仍能启动它。", "Run in the background from start-up. Switched off, programs that need one can still start it.")),
        }
    }

    pub(crate) fn startup(&self, cx: &mut Context<Self>) -> Div {
        let tr = |z: &str, e: &str| self.tr(z, e);
        let mut body = div().flex().flex_col().gap(px(12.));
        let all: Vec<&pg_win::Autostart> = self.autostart.iter().filter(|a| !is_system(&a.exe)).collect();
        body = body.child(self.dimtext(tr("关掉只是让 Windows 跳过它，不删除，可随时再打开。", "Switching one off only makes Windows skip it: nothing is deleted, and it can be switched back on.")));
        if !self.q.is_empty() {
            let found: Vec<&&pg_win::Autostart> = all.iter().filter(|a| self.hit(&[&a.name, &a.exe, &a.command])).collect();
            body = body.child(if found.is_empty() { self.not_found() } else { self.table().children(found.iter().map(|a| self.startup_row(a, cx))) });
            return body.child(self.shield_note());
        }
        let mut menu = self.table().id("start-groups").role(Role::List);
        for g in 0..4u8 {
            let list: Vec<&&pg_win::Autostart> = all.iter().filter(|a| group_of(a.source) == g).collect();
            let off = list.iter().filter(|a| !a.enabled).count();
            let (name, short, _) = self.group_name(g);
            let what = if list.is_empty() { tr(&format!("{short} · 没有"), &format!("{short} · none")) } else if off > 0 { tr(&format!("{short} · {off} 个已关掉"), &format!("{short} · {off} switched off")) } else { short };
            menu = menu.child(self.menu_row(format!("m-group-{g}"), GROUP_ICONS[g as usize], c(FLARE), name, what, Some(self.count(list.len().to_string())), Page::Sub(Sub::StartGroup(g)), cx));
        }
        body.child(menu)
    }

    pub(crate) fn start_group(&self, g: u8, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.));
        let (_, _, what) = self.group_name(g);
        body = body.child(self.dimtext(what));
        let list: Vec<&pg_win::Autostart> = self.autostart.iter().filter(|a| !is_system(&a.exe) && group_of(a.source) == g && self.hit(&[&a.name, &a.exe, &a.command])).collect();
        if list.is_empty() {
            body = body.child(if self.q.is_empty() { self.card().child(self.dimtext(self.tr("没有。", "None."))) } else { self.not_found() });
        } else {
            body = body.child(self.table().id("start-list").role(Role::List).children(list.iter().map(|a| self.startup_row(a, cx))));
        }
        if list.iter().any(|a| pg_win::startup::needs_admin(a)) {
            body = body.child(self.shield_note());
        }
        body
    }
}
