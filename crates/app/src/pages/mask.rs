//! 隐匿面具 (Mask): stand-in folders, made-up ids, hidden windows.

use crate::home::Home;
use crate::nav::Page;
use crate::ui::kit::tone;
use crate::ui::look::{MASK, c, icon};
use gpui::*;
use pg_core::Outcome;

impl Home {
    pub(crate) fn mask_switch(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.data.settings.mask;
        let label = self.tr("隐匿面具", "Mask");
        div().id(id).role(Role::Switch).aria_label(label).aria_toggled(if on { Toggled::True } else { Toggled::False }).cursor_pointer().child(self.switch(on, c(MASK))).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            s.data.settings.mask = !on;
            s.data.save();
            cx.notify();
        }))
    }

    /// The mask settings of one program, besides the made-up computer (pages::fakepc)
    fn mask_card(&self, rule: &pg_core::AppRule, exe: &str, name: &str, cx: &mut Context<Self>) -> Div {
        let mut m = div().flex().flex_col().gap(px(8.)).mt(px(10.)).pt(px(10.)).border_t_1().border_color(self.t.line);
        m = m.child(div().font_weight(FontWeight::SEMIBOLD).text_color(tone(Outcome::Masked)).child(self.tr("隐匿面具", "Mask")));
        let flip = |which: u8| {
            let (e, n) = (exe.to_string(), name.to_string());
            cx.listener(move |s: &mut Home, _: &ClickEvent, _, cx| {
                let r = s.data.settings.app_mut(&e, &n);
                match which {
                    0 => r.mask_folders = !r.mask_folders,
                    1 => r.mask_inject = !r.mask_inject,
                    _ => r.mask_windows = !r.mask_windows,
                }
                s.data.save();
                cx.notify();
            })
        };
        m = m.child(self.toggle("mask-folders", self.tr("替身用户文件夹：它看到的文档、桌面、下载、图片和设置位置都是替身", "Stand-in user folders: its Documents, Desktop, Downloads, Pictures and settings location are stand-ins"), rule.mask_folders).on_click(flip(0)));
        m = m.child(self.toggle("mask-inject", self.tr("在程序内部替换（更彻底，有风险）：假设备标识；用完整路径也只看到替身", "Replace inside the program (more thorough, risky): made-up device ids; stand-ins even for full paths"), rule.mask_inject).on_click(flip(1)));
        if rule.mask_inject {
            m = m.child(self.dimtext(self.tr("给它看假的电脑标识。少数程序开启后打不开或要求重新登录，杀毒软件可能报警。", "It sees made-up computer IDs. A few programs won't start with this or ask you to sign in again; antivirus may flag it.")));
            if let Some(ac) = self.memo(&format!("ac {exe}"), 10, || crate::sys::anti_cheat_near(exe)) {
                m = m.child(self.banner(self.tr(&format!("这个程序旁边有 {ac}：反作弊软件会把程序内部替换视为作弊，可能封号。"), &format!("{ac} sits beside this program: anti-cheat software treats replacing inside a program as cheating and may ban the account.")), tone(Outcome::Blocked)));
            }
        }
        m = m.child(self.toggle("mask-windows", self.tr("看不到其他程序的窗口（可能影响拖放和托盘图标）", "It sees only its own windows (may break drag and drop and tray icons)"), rule.mask_windows).on_click(flip(2)));
        if rule.mask_folders || rule.mask_inject {
            let e = exe.to_string();
            m = m.child(div().flex().child(self.btn("standin", self.tr("打开替身文件夹（放入的文件它能看到）", "Open the stand-in folder (it sees what you put there)"), false).on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if let Some(st) = &s.data.store {
                    let root = st.dir().join("mask").join(pg_core::mask_id(&e));
                    for d in pg_core::STAND_IN_DIRS {
                        let _ = std::fs::create_dir_all(root.join(d));
                    }
                    crate::sys::open_folder(&root);
                }
                cx.notify();
            }))));
        }
        m.child(self.dimtext(self.tr("这几项默认关闭，从 PrismGuard 启动时有效。", "Off unless turned on; works when started from PrismGuard.")))
    }

    pub(crate) fn mask(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let on = self.data.settings.mask;
        let mut body = div().flex().flex_col().gap(px(14.));
        body = body.child(self.hero(
            "mask",
            MASK,
            self.tr("隐匿面具", "Mask"),
            self.tr("让程序看到假的文件夹和电脑标识", "Shows programs stand-in folders and made-up computer IDs"),
            if on { self.tr("已打开", "On") } else { self.tr("已关闭", "Off") },
            self.mask_switch("hero-mask", cx),
        ));
        if !on {
            body = body.child(self.banner(self.tr("隐匿面具已关：程序启动时不戴面具。", "Mask is off: programs start without it."), t.dim));
        }
        body = body.child(self.table().child(self.menu_row(
            "m-fakepc",
            "mask",
            c(MASK),
            self.tr("假电脑", "The made-up computer"),
            self.fake_name(&self.data.settings.fake),
            None,
            Page::Sub(crate::nav::Sub::FakePc),
            cx,
        )));
        // programs in a container wear it from the start: they see the made-up computer
        let faked = |r: &pg_core::AppRule| self.wears(r, &r.exe).is_some();
        let masked: Vec<pg_core::AppRule> = self.data.settings.apps.iter().filter(|r| (r.masked() || faked(r)) && self.hit(&[&r.name, &r.exe])).cloned().collect();
        let add = self.icon_btn("add-masked", "plus", self.tr("添加程序", "Add a program"), true).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.pick_program(
                |s, exe| {
                    let name = pg_win::describe(&exe);
                    s.data.settings.app_mut(&exe, &name).mask_folders = true;
                    s.data.save();
                    s.open(Page::App(exe.to_lowercase()));
                },
                cx,
            );
        }));
        body = body.child(self.section(self.tr(&format!("戴面具的程序（{} 个）", masked.len()), &format!("Programs wearing the mask ({})", masked.len())), add));
        if masked.is_empty() && !self.q.is_empty() {
            body = body.child(self.not_found());
        } else if masked.is_empty() {
            body = body.child(self.card().child(self.dimtext(self.tr("还没有。点“添加程序”。", "None yet. Click \"Add a program\"."))));
        } else {
            let mut table = self.table();
            for (i, r) in masked.iter().enumerate() {
                let name = if r.name.is_empty() { pg_win::describe(&r.exe) } else { r.name.clone() };
                let what: Vec<String> = [(faked(r), self.tr("假电脑", "made-up computer")), (r.mask_folders, self.tr("替身文件夹", "stand-in folders")), (r.mask_inject, self.tr("在程序内部替换", "replaced inside")), (r.mask_windows, self.tr("看不到其他窗口", "no other windows"))].into_iter().filter(|(on, _)| *on).map(|(_, s)| s).collect();
                let key = r.exe.clone();
                table = table.child(
                    div()
                        .id(SharedString::from(format!("masked-{i}")))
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
                        .child(self.badge(&r.exe, &name, 28.))
                        .child(div().flex_1().min_w(px(0.)).child(div().truncate().child(name.clone())).child(div().text_color(t.dim).text_size(px(12.)).child(what.join(" · "))))
                        .children(self.start_btn(format!("start-m-{i}"), &r.exe, &name, cx))
                        .child(icon("chevron", 16., t.faint))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.open(Page::App(key.clone()));
                            cx.notify();
                        })),
                );
            }
            body = body.child(table);
        }
        body.child(self.dimtext(self.tr(
            "面具和拦截网配合着用：关进容器的程序默认就戴着面具，看到的是假电脑。面具只在从 PrismGuard 启动时有效；要真正挡住文件夹，请用“关进容器”。",
            "Mask and Net work together: a program in a container wears the mask from the start and sees a made-up computer. The mask works only when started from PrismGuard; to really keep folders closed, use the container.",
        )))
    }

    pub(crate) fn app_mask(&self, key: &str, cx: &mut Context<Self>) -> Div {
        let Some(a) = self.data.app(key).cloned() else {
            return div().child(self.dimtext(self.tr("没有这个程序的记录。", "No records of this program.")));
        };
        let rule = self.data.settings.app(&a.exe).cloned().unwrap_or_default();
        let mut body = div().flex().flex_col().gap(px(12.));
        if !self.data.settings.mask {
            body = body.child(div().flex().items_center().gap(px(12.)).child(self.banner(self.tr("隐匿面具已整体关闭：这些设置在打开后才起作用。", "Mask is off: these settings apply only once it is on."), self.t.dim).flex_1()).child(self.mask_switch("mask-here", cx)));
        }
        body.child(self.card().child(self.mask_card(&rule, &a.exe, &a.name, cx))).child(self.fake_card(&rule, &a.exe, &a.name, self.own_focus, cx))
    }
}
