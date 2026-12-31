//! The window's state (Home), its text helpers, keeping its records up to date, and drawing it as a whole.

use crate::data::Data;
use crate::demo::{demo_running, sample, sample_autostart};
use crate::nav::{GoBack, Page};
use crate::perf::took;
use crate::picker::Picker;
use crate::ui::look::{FLARE, MASK, NET, Theme, c};
use gpui::*;
use gpui::prelude::FluentBuilder;
use pg_core::{Lang, Line, Outcome, Place};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Windows' own record of device use and what starts with Windows: read beside the window (the scheduled tasks and
/// services take a while). Services PrismGuard switched to manual (`off`) no longer show among those that start by
/// themselves: they are asked for by name.
pub(crate) fn scan_system(off: Vec<String>) -> (Vec<pg_win::DeviceUse>, Vec<pg_win::Autostart>) {
    let mut devices = pg_win::devices();
    devices.sort_by(|a, b| b.start.cmp(&a.start));
    let mut auto = pg_win::autostart(true);
    for n in off {
        if !auto.iter().any(|a| a.source == pg_win::Source::Service && a.key.eq_ignore_ascii_case(&n))
            && let Some(e) = pg_win::startup::service_entry(&n)
        {
            auto.push(e);
        }
    }
    (devices, auto)
}

pub(crate) struct Home {
    pub(crate) t: Theme,
    /// Drawn over Windows' acrylic (glass.rs); false for pictures, which get a solid background
    pub(crate) glass: bool,
    /// A backdrop may show at all (not in pictures)
    pub(crate) can_glass: bool,
    pub(crate) picker: Option<Picker>,
    /// The picker is fading out; bumped each time it opens (its animations start again)
    pub(crate) closing: bool,
    pub(crate) picker_n: u64,
    /// The picker's search box gets the keyboard at the next frame
    pub(crate) focus_pick: bool,
    /// Bumped on every page change: the page's entrance and the light behind it start again
    pub(crate) page_n: u64,
    /// The colour of the light behind the page before the last change
    pub(crate) glow_from: Hsla,
    /// The search box over the page's lists, and the picker's; `q` is the search, lower case, read once per frame
    pub(crate) search: Entity<crate::ui::input::TextField>,
    pub(crate) pick_search: Entity<crate::ui::input::TextField>,
    pub(crate) q: String,
    /// The boxes of the computer filled in by hand (pg_core::fakepc::FIELDS, in its order), and the key of the one that
    /// has the keyboard
    pub(crate) own_fields: Vec<Entity<crate::ui::input::TextField>>,
    pub(crate) own_focus: &'static str,
    /// The pages above the open one, from its tab down (the way back), and how far down each was scrolled
    pub(crate) trail: Vec<Page>,
    pub(crate) saved: Vec<Point<Pixels>>,
    /// How the page came in: from its tab (0), opened from the page before (1), or back (2)
    pub(crate) motion: u8,
    pub(crate) scroll: ScrollHandle,
    /// The window's own focus, so that Esc and Alt+Left reach it when no text box has the keyboard
    pub(crate) focus: FocusHandle,
    /// Your Documents folder and user folder, for showing paths as people know them (made up in the demo)
    pub(crate) docs: std::path::PathBuf,
    pub(crate) home: String,
    /// Start-up entries being switched (waiting for UAC), by id
    pub(crate) busy: HashSet<String>,
    /// A service action waiting for UAC or running: what is being done
    pub(crate) svc_busy: Option<String>,
    pub(crate) page: Page,
    pub(crate) data: Data,
    pub(crate) confirm_wipe: bool,
    /// Protected programs running now, by path in lower case (pg_win::single::running), looked at every 2 seconds on
    /// the Net page and a program's page
    pub(crate) running: HashMap<String, pg_win::single::Running>,
    /// The program whose "end it" was clicked once: a second click ends it
    pub(crate) confirm_end: Option<String>,
    pub(crate) devices: Vec<pg_win::DeviceUse>,
    pub(crate) autostart: Vec<pg_win::Autostart>,
    pub(crate) scanned: u64,
    pub(crate) note: Option<String>,
    pub(crate) icons: crate::ui::look::ProgramIcons,
    /// Flare's pictures: the kind the ranking and the busy hours show (None: all), over 7 days instead of today
    pub(crate) flare_cat: Option<crate::data::stats::Cat>,
    pub(crate) flare_week: bool,
    /// Numbers and bars on their way to new values, and whether one moved in this frame (then another frame is asked for)
    pub(crate) tweens: std::cell::RefCell<HashMap<String, crate::ui::kit::Tween>>,
    /// Numbers on wheels (ui::odometer): from, to, since when
    pub(crate) rolls: std::cell::RefCell<HashMap<String, (f32, f32, std::time::Instant)>>,
    /// Rows of choices (ui::segments): where their parts were last painted, and each row's pill on its spring
    pub(crate) geometry: crate::ui::segments::Geometry,
    pub(crate) springs: std::cell::RefCell<HashMap<String, crate::ui::segments::Spring>>,
    /// One kind of record of every program (pages::kinds): the records, and their lines by stretch of time
    #[allow(clippy::type_complexity)]
    pub(crate) kind_cache: std::cell::RefCell<HashMap<String, (std::time::Instant, std::rc::Rc<Vec<pg_core::Event>>)>>,
    #[allow(clippy::type_complexity)]
    pub(crate) kind_lines_cache: std::cell::RefCell<HashMap<String, (std::time::Instant, std::rc::Rc<Vec<Line>>)>>,
    /// The charts of the program page last drawn: its key, the records' rebuild they come from, and the sums
    pub(crate) app_cache: std::cell::RefCell<Option<(String, std::time::Instant, std::rc::Rc<crate::data::stats::AppStats>)>>,
    pub(crate) animating: std::cell::Cell<bool>,
    /// What pages ask Windows for while drawing (files beside a program, start-up settings), kept a few seconds so
    /// that a page drawn every frame while something moves doesn't ask every frame
    pub(crate) memo: std::cell::RefCell<HashMap<String, (std::time::Instant, std::rc::Rc<dyn std::any::Any>)>>,
    /// Time lines: the stretch chosen on each (by its name), the one being dragged across (its name, where the drag
    /// began), the hour under the pointer
    pub(crate) spans: HashMap<String, (u64, u64)>,
    pub(crate) drag: Option<(String, u64)>,
    pub(crate) hover_bin: Option<(String, usize)>,
    /// Net's picture of the stretch chosen on its time line, kept until the records or the stretch change
    pub(crate) stops_cache: std::cell::RefCell<Option<(Option<(u64, u64)>, std::time::Instant, std::rc::Rc<crate::data::sums::Stops>)>>,
    /// A program's records page: its records of the 7 days (by its key); its lines in the stretch and kind chosen;
    /// the kind chosen (crate::records)
    pub(crate) rec_events: std::cell::RefCell<Option<(String, std::time::Instant, std::rc::Rc<Vec<pg_core::Event>>)>>,
    #[allow(clippy::type_complexity)]
    pub(crate) rec_lines: std::cell::RefCell<Option<(String, Option<(u64, u64)>, Option<usize>, std::time::Instant, std::rc::Rc<Vec<Line>>)>>,
    pub(crate) rec_pick: Option<usize>,
    /// Long lists: how many rows are shown (by the list's name)
    pub(crate) shown: HashMap<String, usize>,
    /// Settings: the list of languages is open
    pub(crate) lang_open: bool,
    /// The window's width, as last drawn; Windows' "show animations" is off (values then jump to where they go)
    pub(crate) vw: f32,
    pub(crate) calm: bool,
    /// Made-up data with the three tools switched off (--off, for screenshots)
    pub(crate) demo_off: bool,
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t0 = std::time::Instant::now();
        pg_core::i18n::set(self.data.settings.lang);
        let t = self.t;
        self.q = self.search.read(cx).query();
        self.own_focus = pg_core::fakepc::FIELDS.iter().zip(&self.own_fields).find(|(_, f)| f.read(cx).focus.is_focused(window)).map_or("", |(k, _)| k.0);
        self.vw = window.viewport_size().width / px(1.);
        self.calm = cx.reduce_motion();
        if self.focus_pick {
            self.focus_pick = false;
            let h = self.pick_search.read(cx).focus.clone();
            window.focus(&h, cx);
        }
        let focused = self.search.read(cx).focus.is_focused(window);
        let head = match &self.page {
            Page::Rules => Some((self.tr("规则", "Rules"), self.tr("你做过的所有决定，均可撤销", "Every decision you made; each can be undone"))),
            Page::Settings => Some((self.tr("设置", "Settings"), self.tr("语言、记录、通知和数据", "Language, recording, notifications and data"))),
            _ => None,
        };
        let was = crate::ui::look::mute(self.off_page());
        let mut body = match self.page.clone() {
            Page::Overview => self.overview(cx),
            Page::Checkup => self.checkup(cx),
            Page::Block => self.block(cx),
            Page::Mask => self.mask(cx),
            Page::Rules => self.rules(cx),
            Page::Settings => self.settings(cx),
            Page::App(k) => self.app_page(&k, cx),
            Page::Sub(s) => self.sub_page(&s, cx),
        };
        crate::ui::look::mute(was);
        if let Some((name, what)) = head {
            body = div().flex().flex_col().child(div().id("page-title").role(Role::Heading).aria_label(name.clone()).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(div().mt(px(2.)).mb(px(16.)).text_color(t.dim).child(what)).child(body);
        }
        // a page under another has the way back above it
        if matches!(self.page, Page::App(_) | Page::Sub(_)) {
            body = div().flex().flex_col().gap(px(12.)).child(self.crumbs(cx)).child(body);
        }
        // each page comes in: from a tab it fades in and rises a little; opened from the page before it slides in
        // from the right, going back from the left
        let m = self.motion;
        let body = body.relative().with_animation(ElementId::NamedInteger("page".into(), self.page_n), Animation::new(Duration::from_millis(300)).with_easing(ease_out_quint()), move |d, k| match m {
            1 => d.opacity(k).left(px(36. * (1. - k))),
            2 => d.opacity(k).left(px(-36. * (1. - k))),
            _ => d.opacity(k).top(px(14. * (1. - k))),
        });
        let main = div().id("main").flex_1().min_h(px(0.)).track_scroll(&self.scroll).overflow_y_scroll().px(px(24.)).pt(px(12.)).pb(px(28.)).child(body);
        let picker = self.picker_view(window, cx);
        // a number or a bar of Flare's pictures is still on its way: draw again at the next frame
        if self.animating.replace(false) {
            window.request_animation_frame();
        }
        let root = div()
            .id("root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(if self.glass { t.bg } else { t.solid })
            .text_color(t.text)
            .font_family(self.lang().font())
            .text_size(px(14.))
            .child(self.glow())
            .child(self.titlebar())
            .child(self.tabs(focused, cx))
            .child(div().h(px(1.)).mx(px(24.)).flex_none().bg(linear_gradient(90., linear_color_stop(crate::ui::look::w(0.0), 0.), linear_color_stop(crate::ui::look::w(0.08), 0.5))))
            .child(main)
            // a program, its shortcut or a folder dragged in from Explorer: for the open picker (Windows gives the
            // paths; nothing is asked of the shell)
            .when(self.picker.is_some(), |d| d.drag_over::<ExternalPaths>(|s, _, _, _| s.border_2().border_color(c(NET))))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| s.dropped(paths, cx)))
            // back: Esc, Alt+Left, the mouse's back button; Esc closes the picker first
            .track_focus(&self.focus)
            // Esc first empties the search box you are typing in, then closes the picker or goes back
            .on_action(cx.listener(|s, _: &GoBack, window, cx| {
                let field = if s.picker.is_some() { s.pick_search.clone() } else { s.search.clone() };
                let typing = field.read(cx).focus.is_focused(window) && !field.read(cx).query().is_empty();
                if typing {
                    field.update(cx, |f, cx| f.clear(cx));
                } else if s.picker.is_some() {
                    s.close_picker(cx);
                } else {
                    s.back();
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _: &MouseDownEvent, _, cx| {
                    s.back();
                    cx.notify();
                }),
            )
            .children(picker);
        took("render", t0);
        root
    }
}

impl Home {
    pub(crate) fn new(demo: bool, glass: bool, cx: &mut Context<Home>) -> Home {
        let mut data = if demo { Data::demo(sample()) } else { Data::load() };
        if demo {
            data.settings.app_mut(r"C:\Program Files\示例网盘\示例网盘.exe", "示例网盘").always = true;
            data.settings.apps.push(pg_core::AppRule { exe: r"c:\program files\示例备份\示例备份.exe".into(), name: "示例备份".into(), contained: true, fake: "dell".into(), ..Default::default() });
            data.settings.apps.push(pg_core::AppRule { exe: r"c:\program files\示例工具\示例工具.exe".into(), name: "示例工具".into(), mask_folders: true, mask_windows: true, ..Default::default() });
            // in its container without its (made-up) chat history allowed, to show what the window says then
            data.settings.apps.push(pg_core::AppRule { exe: r"c:\program files\示例聊天\示例聊天.exe".into(), name: "示例聊天".into(), contained: true, net: true, fake: pg_core::fakepc::OWN.into(), ..Default::default() });
            data.settings.own_pc = [("name".to_string(), "STUDY-PC".to_string())].into();
            data.rebuild();
        }
        let t = crate::ui::look::theme(&data.settings.look);
        let colors = [t.text, t.faint, t.accent, t.accent.opacity(0.32)];
        pg_core::i18n::set(data.settings.lang);
        let search = cx.new(|cx| crate::ui::input::TextField::new(pg_core::tr("搜索这一页：程序、记录、自启动项…", "Search this page: programs, records, start-up…"), colors, cx));
        let pick_search = cx.new(|cx| crate::ui::input::TextField::new(pg_core::tr("搜索程序名或路径", "Search by name or path"), colors, cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        cx.observe(&pick_search, |_, _, cx| cx.notify()).detach();
        let own_fields = pg_core::fakepc::FIELDS.iter().map(|(key, ..)| {
            let v = data.settings.own_pc.get(*key).cloned().unwrap_or_default();
            cx.new(|cx| {
                let mut f = crate::ui::input::TextField::new(pg_core::tr("自动生成", "made up for you"), colors, cx);
                f.set_text(v, cx);
                f
            })
        }).collect::<Vec<_>>();
        for f in &own_fields {
            cx.observe(f, |_, _, cx| cx.notify()).detach();
        }
        let (docs, home) = if demo { (std::path::PathBuf::from(r"C:\Users\example\Documents"), r"C:\Users\example".to_string()) } else { (pg_win::documents(), std::env::var("USERPROFILE").unwrap_or_default()) };
        let mut h = Home { t, glass, can_glass: glass, picker: None, closing: false, picker_n: 0, focus_pick: false, page_n: 0, glow_from: t.accent, search, pick_search, own_fields, own_focus: "", q: String::new(), trail: vec![], saved: vec![], motion: 0, scroll: ScrollHandle::new(), focus: cx.focus_handle(), docs, home, busy: HashSet::new(), svc_busy: None, page: Page::Overview, data, confirm_wipe: false, running: HashMap::new(), confirm_end: None, devices: vec![], autostart: vec![], scanned: 0, note: None, icons: Default::default(), flare_cat: None, flare_week: false, tweens: Default::default(), rolls: Default::default(), geometry: Default::default(), springs: Default::default(), kind_cache: Default::default(), kind_lines_cache: Default::default(), app_cache: Default::default(), animating: Default::default(), memo: Default::default(), spans: HashMap::new(), drag: None, hover_bin: None, stops_cache: Default::default(), rec_events: Default::default(), rec_lines: Default::default(), rec_pick: None, shown: HashMap::new(), lang_open: false, vw: 1100., calm: false, demo_off: false };
        // The first time: the usual folders are closed to every protected program (it can be changed on the Net page)
        if demo {
            h.autostart = sample_autostart();
        }
        h.check_running();
        h.chat_downloads_once();
        if !demo {
            h.check_updates(false);
        }
        if h.data.fresh {
            let zh = h.zh();
            h.data.settings.places = crate::sys::usual_places(zh).into_iter().map(|(n, p)| Place::new(&n, &p.to_string_lossy())).collect();
            h.data.save();
        }
        h
    }

    pub(crate) fn zh(&self) -> bool {
        self.data.settings.lang == Lang::Zh
    }

    /// The text in the language of the settings (Chinese and English written here, the rest from the tables)
    pub(crate) fn tr(&self, zh: &str, en: &str) -> String {
        pg_core::tr(zh, en)
    }

    pub(crate) fn lang(&self) -> Lang {
        self.data.settings.lang
    }

    pub(crate) fn when(&self, at: u64) -> String {
        let (h, m) = pg_store::local_hm(at);
        let d = pg_store::local_day(at);
        if d == self.data.today {
            format!("{h:02}:{m:02}")
        } else {
            let (y, mo, da) = pg_core::civil_from_days(d);
            let (this_year, _, _) = pg_core::civil_from_days(self.data.today);
            if y == this_year { format!("{mo:02}-{da:02} {h:02}:{m:02}") } else { format!("{y}-{mo:02}-{da:02} {h:02}:{m:02}") }
        }
    }

    /// Which protected programs run now; whether that changed
    /// `f()`, asked again only after `secs` seconds (see `memo`)
    pub(crate) fn memo<T: Clone + 'static>(&self, key: &str, secs: u64, f: impl FnOnce() -> T) -> T {
        if let Some((at, v)) = self.memo.borrow().get(key)
            && at.elapsed().as_secs() < secs
            && let Some(v) = v.downcast_ref::<T>()
        {
            return v.clone();
        }
        let v = f();
        self.memo.borrow_mut().insert(key.to_string(), (std::time::Instant::now(), std::rc::Rc::new(v.clone())));
        v
    }

    /// Forgets what `memo` kept, after something was changed
    pub(crate) fn forget_memo(&self) {
        self.memo.borrow_mut().clear();
    }

    /// The programs whose running copies are shown: those in a container, and those always protected
    pub(crate) fn watched(&self) -> Vec<String> {
        self.data.settings.apps.iter().filter(|r| r.contained).map(|r| r.exe.clone()).chain(self.data.guarded.iter().cloned()).collect()
    }

    pub(crate) fn check_running(&mut self) -> bool {
        let now = if self.data.demo { demo_running() } else { pg_win::single::running(&self.watched()) };
        let changed = now != self.running;
        self.running = now;
        changed
    }

    pub(crate) fn rescan(&mut self) {
        if self.data.demo {
            return;
        }
        (self.devices, self.autostart) = scan_system(self.data.services_off());
        self.scanned = pg_store::now();
    }

    /// The search boxes' hints, after the language changed
    pub(crate) fn relabel(&mut self, cx: &mut Context<Self>) {
        let (a, b) = (self.tr("搜索这一页：程序、记录、自启动项…", "Search this page: programs, records, start-up…"), self.tr("搜索程序名或路径", "Search by name or path"));
        self.search.update(cx, |f, cx| {
            f.set_placeholder(a);
            cx.notify();
        });
        self.pick_search.update(cx, |f, cx| {
            f.set_placeholder(b);
            cx.notify();
        });
        for f in self.own_fields.clone() {
            f.update(cx, |f, cx| {
                f.set_placeholder(pg_core::tr("自动生成", "made up for you"));
                cx.notify();
            });
        }
    }

    /// The colour of the light behind each page
    /// Nothing moves: reduced motion asked for in Windows, or the tool of what is being made is switched off
    pub(crate) fn still(&self) -> bool {
        self.calm || crate::ui::look::muted()
    }

    /// Whether this page's tool is switched off (its parts are then grey and still)
    fn off_page(&self) -> bool {
        match self.root() {
            Page::Checkup => !(self.data.demo && !self.demo_off || self.data.settings.flare),
            Page::Block => !self.data.settings.net,
            Page::Mask => !self.data.settings.mask,
            _ => false,
        }
    }

    pub(crate) fn page_color(&self) -> Hsla {
        if self.off_page() {
            return crate::ui::look::gray(c(0x8A8A96));
        }
        match self.root() {
            Page::Checkup | Page::App(_) | Page::Sub(_) => c(FLARE),
            Page::Block => c(NET),
            Page::Mask => c(MASK),
            _ => self.t.accent,
        }
    }

    /// Whether the search finds any of these texts (everything is found when nothing is searched for)
    pub(crate) fn hit(&self, texts: &[&str]) -> bool {
        self.q.is_empty() || texts.iter().any(|s| s.to_lowercase().contains(&self.q))
    }

    /// Records of the last 24 hours with this outcome, by hour (oldest first), as summed up with the rest (Data::hourly)
    pub(crate) fn hourly(&self, o: Outcome) -> (u32, Vec<f32>) {
        let i = match o {
            Outcome::Seen => 0,
            Outcome::Blocked => 1,
            _ => 2,
        };
        self.data.hourly[i].clone()
    }
}
