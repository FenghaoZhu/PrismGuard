//! The pages and the way between them: tabs, pages under pages, the way back, page titles.

use crate::home::Home;
use crate::ui::look::icon;
use gpui::*;
use pg_core::Place;

#[derive(Clone, PartialEq)]
pub(crate) enum Page {
    Overview,
    Checkup,
    Block,
    Mask,
    Rules,
    Settings,
    App(String),
    /// A page opened from another one (a second, third or fourth level; sub.rs)
    Sub(Sub),
}

/// The pages under the tabs' pages
#[derive(Clone, PartialEq)]
pub(crate) enum Sub {
    /// Flare: programs with records; Windows' own and unidentified ones
    Programs,
    SysPrograms,
    /// Flare: programs that start by themselves, in four groups; one group
    Startup,
    StartGroup(u8),
    Devices,
    /// Flare: the network (when programs went online, the sites, the programs); the clipboard (who read what)
    Network,
    Clipboard,
    /// Flare and Net: the protected folders; who touched the files of one (by its path)
    Places,
    Place(String),
    /// One program (by its key): its files in a place (by name); the server names and servers; what was stopped;
    /// the folders it may use; its mask
    Files(String, String),
    Sites(String),
    Refused(String),
    Grants(String),
    AppMask(String),
    /// Mask: the made-up computer programs see
    FakePc,
    /// Every record of one program, by time
    AppRecords(String),
    /// Flare: the programs it leaves alone (open source, reporting nothing)
    Trusted,
    /// Flare: every record of one kind (files, clipboard) of every program, by time (data::stats::Cat by index)
    Kind(usize),
    /// Overview: first times; today's lines; the lines of Windows' own and unidentified programs
    Firsts,
    Timeline,
    SysLines,
    /// What the protections do
    AboutProtection,
    /// Rules: programs with settings; programs cut off the network
    RuleApps,
    Cutoffs,
    /// Net: every stop of the last 7 days
    Stops,
    /// Settings
    Tray,
    Service,
    Footprint,
    Records,
}

actions!(prismguard, [GoBack]);

/// Tabs: page, icon, Chinese, English
pub(crate) const NAV: [(Page, &str, &str, &str); 6] = [
    (Page::Overview, "overview", "概览", "Overview"),
    (Page::Checkup, "flare", "照明弹", "Flare"),
    (Page::Block, "net", "拦截网", "Net"),
    (Page::Mask, "mask", "隐匿面具", "Mask"),
    (Page::Rules, "rules", "规则", "Rules"),
    (Page::Settings, "settings", "设置", "Settings"),
];

/// A page under the tabs' pages by its name, for `--page sub:<name>` (screenshots and tests)
pub(crate) fn sub_by_name(n: &str) -> Option<Sub> {
    let (k, arg) = n.split_once(':').unwrap_or((n, ""));
    Some(match k {
        "programs" => Sub::Programs,
        "startup" => Sub::Startup,
        "group" => Sub::StartGroup(arg.parse().ok()?),
        "devices" => Sub::Devices,
        "network" => Sub::Network,
        "clipboard" => Sub::Clipboard,
        "places" => Sub::Places,
        "place" => Sub::Place(Place::new("", arg).path),
        "timeline" => Sub::Timeline,
        "firsts" => Sub::Firsts,
        "about" => Sub::AboutProtection,
        "rules" => Sub::RuleApps,
        "cutoffs" => Sub::Cutoffs,
        "stops" => Sub::Stops,
        "tray" => Sub::Tray,
        "service" => Sub::Service,
        "footprint" => Sub::Footprint,
        "records" => Sub::Records,
        "grants" => Sub::Grants(arg.to_lowercase()),
        "mask" => Sub::AppMask(arg.to_lowercase()),
        "fakepc" => Sub::FakePc,
        "recs" => Sub::AppRecords(arg.to_lowercase()),
        "trusted" => Sub::Trusted,
        "kind" => Sub::Kind(arg.parse().ok()?),
        _ => return None,
    })
}

/// The page a page is under when it wasn't opened from another one (opened by its name)
pub(crate) fn parent(p: &Page) -> Option<Page> {
    Some(match p {
        Page::App(_) => Page::Sub(Sub::Programs),
        Page::Sub(s) => match s {
            Sub::Programs | Sub::Startup | Sub::Devices | Sub::Places | Sub::Network | Sub::Clipboard | Sub::Trusted | Sub::Kind(_) => Page::Checkup,
            Sub::SysPrograms => Page::Sub(Sub::Programs),
            Sub::StartGroup(_) => Page::Sub(Sub::Startup),
            Sub::Place(_) => Page::Sub(Sub::Places),
            Sub::Files(k, _) | Sub::Sites(k) | Sub::Refused(k) | Sub::Grants(k) | Sub::AppMask(k) | Sub::AppRecords(k) => Page::App(k.clone()),
            Sub::Firsts | Sub::Timeline | Sub::SysLines => Page::Overview,
            Sub::AboutProtection | Sub::Stops => Page::Block,
            Sub::FakePc => Page::Mask,
            Sub::RuleApps | Sub::Cutoffs => Page::Rules,
            Sub::Tray | Sub::Service | Sub::Footprint | Sub::Records => Page::Settings,
        },
        _ => return None,
    })
}

/// The pages above one, from the tab down
fn parents(p: &Page) -> Vec<Page> {
    let mut v = vec![];
    let mut at = p.clone();
    while let Some(up) = parent(&at) {
        v.push(up.clone());
        at = up;
    }
    v.reverse();
    v
}

impl Home {
    /// To a tab's page, or to a page by its name: the way back is the pages above it
    pub(crate) fn go(&mut self, p: Page) {
        let from = self.page_color();
        self.trail = parents(&p);
        self.saved = vec![point(px(0.), px(0.)); self.trail.len()];
        self.motion = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.show(p, from);
    }

    /// Opens a page from this one: "back" returns here, scrolled where it was
    pub(crate) fn open(&mut self, p: Page) {
        if p == self.page {
            return;
        }
        let from = self.page_color();
        self.trail.push(self.page.clone());
        self.saved.push(self.scroll.offset());
        self.motion = 1;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.show(p, from);
    }

    pub(crate) fn back(&mut self) {
        let n = self.trail.len();
        if n > 0 {
            self.back_to(n - 1);
        }
    }

    /// Back to the page `i` places down the way back
    fn back_to(&mut self, i: usize) {
        if i >= self.trail.len() {
            return;
        }
        let from = self.page_color();
        let p = self.trail[i].clone();
        let at = self.saved.get(i).copied().unwrap_or(point(px(0.), px(0.)));
        self.trail.truncate(i);
        self.saved.truncate(i);
        self.motion = 2;
        self.scroll.set_offset(at);
        self.show(p, from);
    }

    pub(crate) fn show(&mut self, p: Page, from: Hsla) {
        let root = self.trail.first().cloned().unwrap_or_else(|| p.clone());
        if root == Page::Checkup && pg_store::now() - self.scanned > 2 {
            self.rescan();
        }
        if p != self.page {
            self.glow_from = from;
            self.page_n += 1;
        }
        self.page = p;
        self.confirm_wipe = false;
        self.note = None;
    }

    /// The tab the open page is under
    pub(crate) fn root(&self) -> Page {
        self.trail.first().cloned().unwrap_or_else(|| self.page.clone())
    }

    /// Whether the search box searches this page
    pub(crate) fn searchable(&self) -> bool {
        match &self.page {
            Page::Settings | Page::App(_) => false,
            Page::Sub(s) => !matches!(s, Sub::Grants(_) | Sub::AppMask(_) | Sub::FakePc | Sub::AboutProtection | Sub::Tray | Sub::Service | Sub::Footprint | Sub::Records),
            _ => true,
        }
    }

    /// The name of a page, as in the line of names above it
    pub(crate) fn title(&self, p: &Page) -> String {
        let tr = |z: &str, e: &str| self.tr(z, e);
        match p {
            Page::Overview => tr("概览", "Overview"),
            Page::Checkup => tr("照明弹", "Flare"),
            Page::Block => tr("拦截网", "Net"),
            Page::Mask => tr("隐匿面具", "Mask"),
            Page::Rules => tr("规则", "Rules"),
            Page::Settings => tr("设置", "Settings"),
            Page::App(k) => self.data.app(k).map(|a| a.name.clone()).unwrap_or_else(|| k.clone()),
            Page::Sub(s) => match s {
                Sub::Programs => tr("程序", "Programs"),
                Sub::SysPrograms | Sub::SysLines => tr("系统组件和认不出的程序", "Windows components and unidentified programs"),
                Sub::Startup => tr("自动启动的程序", "Programs that start by themselves"),
                Sub::StartGroup(g) => self.group_name(*g).0,
                Sub::Devices => tr("摄像头、麦克风、定位", "Camera, microphone, location"),
                Sub::Network => tr("网络", "Network"),
                Sub::Clipboard => tr("剪贴板", "Clipboard"),
                Sub::Places => tr("受保护的文件夹", "Protected folders"),
                Sub::Place(path) => self.place_name(path),
                Sub::Files(_, place) => tr(&format!("「{place}」里的文件"), &format!("Files in {place}")),
                Sub::Sites(_) => tr("网址和服务器", "Server names and servers"),
                Sub::Refused(_) => tr("被拦下的", "What was stopped"),
                Sub::Grants(_) => tr("允许它用的文件夹", "Folders it may use"),
                Sub::AppMask(_) => tr("隐匿面具", "Mask"),
                Sub::FakePc => tr("假电脑", "The made-up computer"),
                Sub::AppRecords(_) => tr("全部记录", "All records"),
                Sub::Trusted => tr("不监督的程序", "Programs not watched"),
                Sub::Kind(i) => match crate::data::stats::CATS.get(*i) {
                    Some(crate::data::stats::Cat::Files) => tr("文件记录", "File records"),
                    Some(crate::data::stats::Cat::Clip) => tr("剪贴板记录", "Clipboard records"),
                    _ => tr("记录", "Records"),
                },
                Sub::Firsts => tr("第一次", "First times"),
                Sub::Timeline => tr("今天的时间线", "Today"),
                Sub::AboutProtection => tr("几种保护有什么不同", "How the protections differ"),
                Sub::RuleApps => tr("设置过的程序", "Programs you set up"),
                Sub::Cutoffs => tr("全系统断网的程序", "Programs cut off the network"),
                Sub::Stops => tr("每一次拦截", "Every stop"),
                Sub::Tray => tr("托盘里的 PrismGuard", "PrismGuard in the tray"),
                Sub::Service => tr("照明弹服务", "Flare service"),
                Sub::Footprint => tr("PrismGuard 在别处放的东西", "What PrismGuard keeps elsewhere"),
                Sub::Records => tr("记录的保存", "Keeping the records"),
            },
        }
    }

    fn place_name(&self, path: &str) -> String {
        self.data.settings.places.iter().find(|p| p.path == path).map(|p| p.name.clone()).unwrap_or_else(|| path.rsplit('\\').next().unwrap_or(path).to_string())
    }

    /// The way back above a page: the button, then the names of the pages above it (each opens its page)
    pub(crate) fn crumbs(&self, cx: &mut Context<Self>) -> Div {
        let t = self.t;
        let mut d = div().flex().items_center().gap(px(6.)).min_w(px(0.)).text_size(px(13.));
        d = d.child(self.icon_btn("back", "back", self.tr("返回", "Back"), false).mr(px(6.)).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
            s.back();
            cx.notify();
        })));
        for (i, p) in self.trail.iter().enumerate() {
            d = d
                .child(
                    div()
                        .id(ElementId::NamedInteger("crumb".into(), i as u64))
                        .role(Role::Link)
                        .flex_none()
                        .text_color(t.dim)
                        .cursor_pointer()
                        .hover(|s| s.text_color(t.text))
                        .child(self.title(p))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.back_to(i);
                            cx.notify();
                        })),
                )
                .child(icon("chevron", 13., t.faint));
        }
        d.child(div().min_w(px(0.)).truncate().text_color(t.text).child(self.title(&self.page)))
    }

    /// A page under a tab's page: its name, what just happened, and what is on it
    pub(crate) fn sub_page(&self, s: &Sub, cx: &mut Context<Self>) -> Div {
        let body = match s {
            Sub::Programs => self.programs(false, cx),
            Sub::SysPrograms => self.programs(true, cx),
            Sub::Startup => self.startup(cx),
            Sub::StartGroup(g) => self.start_group(*g, cx),
            Sub::Devices => self.devices_page(cx),
            Sub::Network => self.network_page(cx),
            Sub::Clipboard => self.clipboard_page(cx),
            Sub::Places => self.places_page(cx),
            Sub::Place(p) => self.place_page(p, cx),
            Sub::Files(k, p) => self.files_page(k, p),
            Sub::Sites(k) => self.sites_page(k),
            Sub::Refused(k) => self.refused_page(k, cx),
            Sub::AppRecords(k) => self.app_records_page(k, cx),
            Sub::Trusted => self.trust_page(cx),
            Sub::Kind(i) => self.kind_page(crate::data::stats::CATS[(*i).min(4)], cx),
            Sub::Grants(k) => self.grants_page(k, cx),
            Sub::AppMask(k) => self.app_mask(k, cx),
            Sub::FakePc => self.fake_page(self.own_focus, cx),
            Sub::Firsts => self.lines_page(0, cx),
            Sub::Timeline => self.lines_page(1, cx),
            Sub::SysLines => self.lines_page(2, cx),
            Sub::AboutProtection => self.about_protection(cx),
            Sub::RuleApps => self.rule_apps(cx),
            Sub::Cutoffs => self.cutoffs(cx),
            Sub::Stops => self.stops_page(cx),
            Sub::Tray => self.tray_card(cx),
            Sub::Service => self.service_card(cx),
            Sub::Footprint => self.system_card(cx),
            Sub::Records => self.records_card(cx),
        };
        let mut page = div().flex().flex_col().gap(px(14.)).child(div().id("page-title").role(Role::Heading).aria_label(self.title(&self.page)).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(self.title(&self.page)));
        if let Some(n) = &self.note {
            page = page.child(self.notice(n.clone(), self.t.accent));
        }
        page.child(body)
    }
}
