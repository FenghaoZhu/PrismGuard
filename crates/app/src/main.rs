//! PrismGuard: shows what programs do with your clipboard, network, camera, microphone and location, which
//! programs start with Windows, and starts the programs you choose inside a container that only gets the
//! folders you allow. The records come from PrismGuardAgent, the tray program: opening this window starts it, closing
//! the window leaves it running, and quitting it from the tray menu closes the window too.
//!   PrismGuard [--demo] [--screenshot file.png] [--behind]
//!   --demo shows made-up records instead of yours (for screenshots); --screenshot saves the window and ends;
//!   --page checkup|block|mask|rules|settings|app:<exe>|sub:<name> opens that page first (sub_by_name); --pick
//!   opens the program picker over it; --from block|mask|rules opens --page as if clicked on that page.
//!   PrismGuard --make-shortcut <program.exe> <folder>   (for tests) makes a protected shortcut there and reads it back
//!   PrismGuard --apply [--out <file>] protect <exe> | unprotect <exe> | install-service | remove-service | remove-all
//!                    | unwatch --user <SID> <folder>... | pause | unblock | allow-once | net-off
//!   started by the window through UAC for what only an administrator may do (service::run_apply)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(windows)]

mod actions;
mod data;
mod demo;
mod home;
mod nav;
mod pages;
mod perf;
mod refresh;
mod picker;
mod service;
mod sys;
mod ui;
mod update;

use crate::demo::MANY;
use crate::home::Home;
use crate::nav::{GoBack, Page, sub_by_name};
use gpui::*;
use pg_core::Lang;

fn main() {
    // DLLs by name from System32 first, never one put beside this program (pg_win::safe::harden)
    pg_win::safe::harden();
    let mut l = std::env::args_os().skip(1);
    let (mut shot, mut behind, mut demo, mut page, mut pick, mut from) = (None, false, false, Page::Overview, false, None);
    let mut off = false;
    let mut lang = None;
    let mut down = 0f32;
    let mut span: Option<(String, u64)> = None;
    let mut lang_list = false;
    let mut light = false;
    while let Some(a) = l.next() {
        match a.to_str() {
            Some("--screenshot") => shot = l.next().map(std::path::PathBuf::from),
            // Opens below the other windows without taking the focus, for measuring
            Some("--behind") => behind = true,
            Some("--demo") => demo = true,
            // with --demo: N times as many made-up records (for measuring)
            Some("--many") => MANY.store(l.next().and_then(|n| n.into_string().ok()).and_then(|n| n.parse().ok()).unwrap_or(1), std::sync::atomic::Ordering::Relaxed),
            // with --demo: the three tools switched off (for screenshots)
            Some("--off") => off = true,
            // with --demo: shown in another language (for screenshots)
            Some("--lang") => lang = l.next().and_then(|c| c.into_string().ok()).and_then(|c| Lang::from_code(&c)),
            // scrolls the page down this many pixels (for screenshots of a long page)
            // for pictures of a page: the last N hours chosen on a time line (by its name)
            Some("--span") => span = l.next().and_then(|n| n.into_string().ok()).zip(l.next().and_then(|h| h.into_string().ok()).and_then(|h| h.parse().ok())),
            // for pictures of Settings: the list of languages open
            Some("--lang-list") => lang_list = true,
            // for pictures: the light look
            Some("--light") => light = true,
            Some("--scroll") => down = l.next().and_then(|p| p.into_string().ok()).and_then(|p| p.parse().ok()).unwrap_or(0.),
            // opens the program picker over the page (for screenshots)
            Some("--pick") => pick = true,
            // opens --page as if it was clicked on this page (for screenshots)
            Some("--from") => {
                from = match l.next().and_then(|p| p.into_string().ok()).as_deref() {
                    Some("block") => Some(Page::Block),
                    Some("mask") => Some(Page::Mask),
                    Some("rules") => Some(Page::Rules),
                    _ => None,
                }
            }
            Some("--page") => {
                page = match l.next().and_then(|p| p.into_string().ok()).as_deref() {
                    Some("checkup") => Page::Checkup,
                    Some("block") => Page::Block,
                    Some("mask") => Page::Mask,
                    Some("rules") => Page::Rules,
                    Some("settings") => Page::Settings,
                    Some(app) if app.starts_with("app:") => Page::App(app[4..].to_lowercase()),
                    Some(sub) if sub.starts_with("sub:") => sub_by_name(&sub[4..]).map(Page::Sub).unwrap_or(Page::Overview),
                    _ => Page::Overview,
                }
            }
            Some("--apply") => {
                let words: Vec<String> = l.by_ref().map(|w| w.to_string_lossy().into_owned()).collect();
                std::process::exit(crate::service::run_apply(&words));
            }
            Some("--make-shortcut") => {
                let (exe, dir) = (l.next().unwrap_or_default(), l.next().unwrap_or_default());
                let exe = exe.to_string_lossy().into_owned();
                match crate::sys::make_shortcut(&exe, &pg_win::describe(&exe), std::path::Path::new(&dir), true).map(|p| { let r = crate::sys::read_shortcut(&p).unwrap_or_default(); (p, r) }) {
                    Ok((p, (target, args))) => println!("made {}\n  starts {target}\n  with {args}", p.display()),
                    Err(e) => println!("error {e}"),
                }
                return;
            }
            _ => {}
        }
    }
    let behind = behind || shot.is_some();
    // pictures are taken without Windows' acrylic, which they can't show
    let glass = shot.is_none();
    let real = !demo && shot.is_none();
    if real {
        // one window: opening PrismGuard again brings the open one to the front
        if crate::sys::activate_existing() {
            return;
        }
        // PrismGuard runs in the tray: opening the window starts it there
        if !crate::sys::agent_running() {
            let _ = crate::sys::start_agent();
        }
    }
    gpui_platform::application().with_assets(crate::ui::look::Assets).run(move |cx: &mut App| {
        crate::ui::input::bind(cx);
        cx.bind_keys([KeyBinding::new("escape", GoBack, None), KeyBinding::new("alt-left", GoBack, None)]);
        let b = Bounds::centered(None, size(px(1120.), px(760.)), cx);
        let opt = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(b)),
            titlebar: Some(TitlebarOptions { title: Some("PrismGuard".into()), appears_transparent: true, traffic_light_position: None }),
            focus: !behind,
            window_min_size: Some(size(px(900.), px(560.))),
            window_background: if glass { WindowBackgroundAppearance::MicaBackdrop } else { WindowBackgroundAppearance::Opaque },
            // the moving dots stay as smooth behind other windows: the graphics card moves them, the window isn't drawn
            // again for them, so there is nothing to save by slowing them down
            inactive_frame_interval: None,
            ..Default::default()
        };
        // closing the window leaves PrismGuard in the tray; quitting it there closes the window too
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        if real {
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().spawn(async { crate::sys::wait_quit() }).await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        }
        let win = cx.open_window(opt, move |window, cx| {
            let view = cx.new(|cx| {
                Home::keep_fresh(demo, cx);
                let mut h = Home::new(demo, glass, cx);
                if let Some(code) = lang.filter(|_| demo) {
                    h.data.settings.lang = code;
                    pg_core::i18n::set(code);
                    h.relabel(cx);
                }
                if demo && off {
                    h.demo_off = true;
                    (h.data.settings.net, h.data.settings.mask, h.data.settings.flare) = (false, false, false);
                }
                if let Some(f) = from.clone() {
                    h.go(f);
                    h.open(page.clone());
                } else {
                    h.go(page.clone());
                }
                if pick {
                    h.pick_program(|_, _| {}, cx);
                }
                h
            });
            let f = view.read(cx).focus.clone();
            window.focus(&f, cx);
            view
        });
        cx.spawn(async move |cx| match win.await {
            Ok(h) => {
                let _ = h.update(cx, |s, w, cx| {
                    if glass && !crate::ui::glass::apply(w, &s.data.settings.look) {
                        s.glass = false;
                        cx.notify();
                    }
                    if behind {
                        crate::ui::shot::lower(w);
                    }
                    if down > 0. {
                        s.scroll.set_offset(point(px(0.), px(-down)));
                    }
                    s.lang_open = lang_list;
                    if light {
                        let look = pg_core::Look { light: true, ..s.data.settings.look };
                        s.data.settings.look = look;
                        s.t = crate::ui::look::theme(&look);
                    }
                    if let Some((id, hours)) = &span {
                        let end = (pg_store::now() / 3600 + 1) * 3600;
                        s.spans.insert(id.clone(), (end - hours * 3600, end));
                    }
                    if let Some(p) = shot {
                        crate::ui::shot::after(w, 30, p);
                    }
                });
            }
            Err(e) => {
                eprintln!("The window couldn't be opened: {e}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
