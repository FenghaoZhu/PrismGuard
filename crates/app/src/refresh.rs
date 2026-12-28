//! Keeping the window up to date: it wakes when the tray program writes a record (Windows tells it) and every two
//! seconds; what takes a while (summing the records up, Windows' device records and start-up entries, the running
//! programs) is done beside the window, so drawing never waits for it.

use crate::demo::demo_running;
use crate::home::{Home, scan_system};
use crate::nav::Page;
use crate::perf::took;
use gpui::*;
use std::time::Duration;

impl Home {
    /// Starts the loop for this window; it ends with the window
    pub(crate) fn keep_fresh(demo: bool, cx: &mut Context<Home>) {
        // Wakes when the agent writes a record or its status (Windows tells), and every 2 seconds for the day
        // change and, on the Flare page, Windows' device records. Nothing is read in between.
        let h = if demo {
            0
        } else {
            let dir = pg_store::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            crate::sys::watch(&dir)
        };
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            loop {
                if demo {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                } else {
                    cx.background_executor().spawn(async move { crate::sys::wait_change(h, 2000) }).await;
                }
                // what changed is read here; what takes a while (summing up the records, Windows' device
                // records and start-up entries, the running programs) is done beside the window, so that
                // drawing never waits for it
                let work = this.update(cx, |s, cx| {
                    let t0 = std::time::Instant::now();
                    let (changed, want) = s.data.refresh();
                    took("refresh", t0);
                    if changed {
                        cx.notify();
                    }
                    let job = (want && !s.data.summing).then(|| s.data.begin());
                    let app_job = job.as_ref().and_then(|_| s.app_job());
                    let scan = (!s.data.demo && (s.root() == Page::Checkup || matches!(s.page, Page::App(_))) && pg_store::now() - s.scanned >= 3).then(|| {
                        s.scanned = pg_store::now();
                        s.data.services_off()
                    });
                    let exes = (matches!(s.root(), Page::Block | Page::Overview | Page::Mask) || matches!(s.page, Page::App(_))).then(|| s.watched());
                    (job, app_job, scan, exes)
                });
                let Ok((job, app_job, scan, exes)) = work else { break };
                let (sum, app_done, scanned, running) = cx
                    .background_executor()
                    .spawn(async move {
                        let t0 = std::time::Instant::now();
                        let sum = job.map(|j| j.run());
                        let app_done = app_job.map(|j| j.run());
                        took("summary", t0);
                        let scanned = scan.map(scan_system);
                        let running = exes.map(|e| if demo { demo_running() } else { pg_win::single::running(&e) });
                        (sum, app_done, scanned, running)
                    })
                    .await;
                let alive = this.update(cx, |s, cx| {
                    let mut changed = false;
                    if let Some(sum) = sum {
                        s.data.apply(sum);
                        if let Some(d) = app_done {
                            s.app_done(d);
                        }
                        changed = true;
                    }
                    if let Some((d, a)) = scanned {
                        (s.devices, s.autostart) = (d, a);
                        changed = true;
                    }
                    if let Some(r) = running
                        && r != s.running
                    {
                        s.running = r;
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}
