//! Who read the clipboard: Windows writes event 706 to Microsoft-Windows-Kernel-Clipboard/Operational for every
//! read, with the reader's process id and file name and the process id of whoever put the content there.
//! Interactive users may read that log (its access list gives IU read), so no special rights are needed.
use crate::Rec;
use pg_core::Kind;
use std::sync::Arc;
use windows_sys::Win32::System::EventLog::*;

pub fn start(rec: Arc<Rec>) {
    let ctx = Arc::into_raw(rec.clone()) as *const core::ffi::c_void;
    let channel = pg_win::wide("Microsoft-Windows-Kernel-Clipboard/Operational");
    let query = pg_win::wide("*[System[EventID=706]]");
    // SAFETY: the context is a leaked Arc that lives as long as the process; the callback matches the signature
    let h = unsafe { EvtSubscribe(0, std::ptr::null_mut(), channel.as_ptr(), query.as_ptr(), 0, ctx, Some(on_event), EvtSubscribeToFutureEvents) };
    if h == 0 {
        rec.set("clipboard", &format!("error {}", std::io::Error::last_os_error()));
    } else {
        rec.set("clipboard", "ok");
    }
}

unsafe extern "system" fn on_event(action: EVT_SUBSCRIBE_NOTIFY_ACTION, ctx: *const core::ffi::c_void, ev: EVT_HANDLE) -> u32 {
    if action != EvtSubscribeActionDeliver {
        return 0;
    }
    // SAFETY: ctx is the Arc leaked in start
    let rec = unsafe { &*(ctx as *const Rec) };
    let Some(xml) = render(ev) else { return 0 };
    let num = |k: &str| field(&xml, k).and_then(|v| v.parse::<u32>().ok());
    let (Some(reader), Some(owner)) = (num("CallerPid"), num("OwnerPid")) else { return 0 };
    let at = system_time(&xml).unwrap_or_else(pg_store::now);
    // The reader may already have ended: then the file name from the event is all there is. A tool reading it
    // (PowerShell's Get-Clipboard) reads it for the program that started it.
    let (app, exe) = match pg_win::whose_acting(reader) {
        pg_win::Whose::Program(e) => (pg_win::describe(&e), e),
        // another person's session reads that person's clipboard, not this one's
        pg_win::Whose::SomeoneElse => return 0,
        pg_win::Whose::Unknown => (field(&xml, "ProcessName").unwrap_or_else(|| format!("#{reader}")), String::new()),
    };
    pg_core::i18n::set(rec.store.settings().lang);
    // A program that copies without a window of its own leaves no owner (0)
    let from = if owner == reader {
        pg_core::tr("它自己", "itself")
    } else {
        pg_win::exe_of(owner).or_else(|| pg_win::image_of(owner)).map(|e| pg_win::describe(&e)).unwrap_or_else(|| pg_core::tr("未知程序", "an unknown program"))
    };
    rec.record(at, &app, &exe, Kind::Clipboard, &from);
    0
}

fn render(ev: EVT_HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 4096];
    let (mut used, mut props) = (0u32, 0u32);
    // SAFETY: the buffer is as many bytes as we say
    unsafe {
        if EvtRender(0, ev, EvtRenderEventXml, (buf.len() * 2) as u32, buf.as_mut_ptr() as _, &mut used, &mut props) == 0 {
            buf = vec![0u16; used as usize / 2 + 1];
            if EvtRender(0, ev, EvtRenderEventXml, (buf.len() * 2) as u32, buf.as_mut_ptr() as _, &mut used, &mut props) == 0 {
                return None;
            }
        }
    }
    let n = (used as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
}

/// The text of <Data Name='k'>...</Data>
pub fn field(xml: &str, k: &str) -> Option<String> {
    for q in ['\'', '"'] {
        let tag = format!("Name={q}{k}{q}>");
        if let Some(i) = xml.find(&tag) {
            let rest = &xml[i + tag.len()..];
            return rest.find('<').map(|j| rest[..j].to_string());
        }
    }
    None
}

/// SystemTime='2026-12-25T11:35:13.1234567Z' as seconds since 1970
pub fn system_time(xml: &str) -> Option<u64> {
    let i = xml.find("SystemTime=")? + 12;
    let t = xml.get(i..i + 19)?;
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let days = pg_core::days_from_civil(n(0, 4)?, n(5, 7)? as u32, n(8, 10)? as u32);
    Some((days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?) as u64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn fields() {
        let x = "<Event><System><TimeCreated SystemTime='2026-12-25T11:35:13.1234567Z'/></System><EventData><Data Name='CallerPid'>1234</Data><Data Name='ProcessName'>demo.exe</Data></EventData></Event>";
        assert_eq!(super::field(x, "CallerPid").as_deref(), Some("1234"));
        assert_eq!(super::field(x, "ProcessName").as_deref(), Some("demo.exe"));
        assert_eq!(super::field(x, "OwnerPid"), None);
        assert_eq!(super::system_time(x), Some(1_798_198_513));
    }
}
