//! PrismGuardService: runs as LocalSystem, reads the system's file, process, network and keyboard events and keeps, for
//! each person who asked, encrypted records of what programs did in the places they watch. Talks to the window through
//! \\.\pipe\PrismGuard.
//!
//!   PrismGuardService                        started by Windows as the service
//!   PrismGuardService --console [--for S]    the same in this window (tests); without administrator rights only the
//!                                            keyboard and server-name parts work
//!   PrismGuardService --install [--manual]   adds the service, or points it at this program (administrator)
//!   PrismGuardService --uninstall [--purge]  stops and removes it, and every network block it made; --purge also
//!                                            deletes its records
//!   PrismGuardService --blocks               how many of its network filters Windows holds (tests)
//!   --data <folder>   keep the records there instead of %ProgramData%\PrismGuard (kept in the service's command line)
//!   --pipe <name>     answer on another pipe (tests; clients then need PRISMGUARD_PIPE)
mod elsewhere;
mod folder;
mod guard;
mod pipe;
mod places;
mod procs;
mod sink;
mod trace;
mod wall;

use sink::Sink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Services::*;

const SERVICE: &str = "PrismGuardService";

struct Args {
    data: PathBuf,
    pipe: String,
    console: bool,
    install: bool,
    manual: bool,
    uninstall: bool,
    purge: bool,
    blocks: bool,
    seconds: Option<u64>,
    given_data: bool,
}

fn args() -> Args {
    let v: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| v.iter().position(|a| a == flag).and_then(|i| v.get(i + 1)).cloned();
    let has = |flag: &str| v.iter().any(|a| a == flag);
    let given = after("--data");
    Args {
        data: given.clone().map(PathBuf::from).unwrap_or_else(|| pg_win::safe::program_data().join("PrismGuard")),
        pipe: after("--pipe").filter(|p| p.starts_with(r"\\.\pipe\")).unwrap_or_else(|| pg_win::pipe::DEFAULT.into()),
        console: has("--console"),
        install: has("--install"),
        manual: has("--manual"),
        uninstall: has("--uninstall"),
        purge: has("--purge"),
        blocks: has("--blocks"),
        seconds: after("--for").and_then(|s| s.parse().ok()),
        given_data: given.is_some(),
    }
}

fn elevated() -> bool {
    use windows_sys::Win32::System::Threading::*;
    let mut t = std::ptr::null_mut();
    // SAFETY: our own token, closed after
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), windows_sys::Win32::Security::TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let e = procs::token_elevated(t);
        CloseHandle(t);
        e
    }
}

static STOP: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn ask_stop() {
    *STOP.0.lock().unwrap_or_else(|p| p.into_inner()) = true;
    STOP.1.notify_all();
}

/// Starts everything, runs until asked to stop (or for `seconds`), then writes what is pending
fn run(a: &Args, started: impl FnOnce()) {
    // as SYSTEM: only a folder that is the service's own (folder.rs says why); in a test window as you: any
    let data = if elevated() {
        let (dir, how) = folder::prepare(&a.data);
        trace::set("records folder", how);
        // none to trust: no records rather than records somewhere someone else chose
        match dir {
            Some(d) => d,
            None => return,
        }
    } else {
        let _ = std::fs::create_dir_all(&a.data);
        a.data.clone()
    };
    let sink = Arc::new(Sink::new(&data));
    wall::start(sink.clone());
    guard::start(sink.clone());
    let s = sink.clone();
    let tracer = std::thread::spawn(move || trace::run(s));
    let s = sink.clone();
    let name = a.pipe.clone();
    std::thread::spawn(move || pipe::serve(s, &name));
    let s = sink.clone();
    let quit = Arc::new(AtomicBool::new(false));
    let q = quit.clone();
    let ticker = std::thread::spawn(move || {
        let mut t = 0u64;
        while !q.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(1));
            t += 1;
            s.flush(false);
            procs::tidy();
            if t % 2 == 0 {
                wall::tick();
            }
            if t % 3 == 0 {
                guard::refresh();
            }
            if t % 5 == 0
                && let Some(n) = trace::query_lost()
            {
                trace::LOST.store(n, Ordering::Relaxed);
            }
            if t % 60 == 0 {
                // a drive plugged in
                s.recompile();
            }
            if t % 3600 == 1 {
                s.prune();
            }
        }
    });
    started();
    let until = a.seconds.map(|n| Instant::now() + Duration::from_secs(n));
    let mut g = STOP.0.lock().unwrap_or_else(|p| p.into_inner());
    while !*g {
        if until.is_some_and(|u| Instant::now() >= u) {
            break;
        }
        let wait = until.map(|u| u.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_secs(3600));
        g = STOP.1.wait_timeout(g, wait).unwrap_or_else(|p| p.into_inner()).0;
    }
    drop(g);
    if let Some(n) = trace::query_lost() {
        trace::LOST.store(n, Ordering::Relaxed);
    }
    trace::stop();
    let _ = tracer.join();
    quit.store(true, Ordering::Relaxed);
    let _ = ticker.join();
    sink.flush(true);
}

// ---- as a Windows service ----

static STATUS_HANDLE: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

fn report(state: SERVICE_STATUS_CURRENT_STATE, wait_ms: u32) {
    let s = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: 0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_ms,
    };
    // SAFETY: the handle came from RegisterServiceCtrlHandlerExW
    unsafe { SetServiceStatus(STATUS_HANDLE.load(Ordering::Acquire), &s) };
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            report(SERVICE_STOP_PENDING, 10_000);
            ask_stop();
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn service_main(_: u32, _: *mut windows_sys::core::PWSTR) {
    let name = pg_win::wide(SERVICE);
    // SAFETY: documented call; the handler is a plain function
    let h = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), std::ptr::null()) };
    if h.is_null() {
        return;
    }
    STATUS_HANDLE.store(h, Ordering::Release);
    report(SERVICE_START_PENDING, 5_000);
    run(&args(), || report(SERVICE_RUNNING, 0));
    report(SERVICE_STOPPED, 0);
}

// ---- install ----

fn install(a: &Args) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = format!("\"{}\"", exe.display());
    if a.given_data {
        cmd += &format!(" --data \"{}\"", a.data.display());
    }
    // SAFETY: documented calls; handles closed
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CREATE_SERVICE);
        if scm.is_null() {
            return Err(format!("service manager: error {} (needs administrator rights)", GetLastError()));
        }
        let svc = CreateServiceW(
            scm,
            pg_win::wide(SERVICE).as_ptr(),
            pg_win::wide("PrismGuard Service").as_ptr(),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            if a.manual { SERVICE_DEMAND_START } else { SERVICE_AUTO_START },
            SERVICE_ERROR_NORMAL,
            pg_win::wide(&cmd).as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        );
        let start = if a.manual { SERVICE_DEMAND_START } else { SERVICE_AUTO_START };
        let svc = if svc.is_null() && GetLastError() == ERROR_SERVICE_EXISTS {
            // installed before (an older copy, or from another folder): point it at this program
            let s = OpenServiceW(scm, pg_win::wide(SERVICE).as_ptr(), SERVICE_ALL_ACCESS);
            if !s.is_null() && ChangeServiceConfigW(s, SERVICE_NO_CHANGE, start, SERVICE_NO_CHANGE, pg_win::wide(&cmd).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null()) == 0 {
                let e = GetLastError();
                CloseServiceHandle(s);
                CloseServiceHandle(scm);
                return Err(format!("change: error {e}"));
            }
            s
        } else {
            svc
        };
        if svc.is_null() {
            let e = GetLastError();
            CloseServiceHandle(scm);
            return Err(format!("error {e}"));
        }
        let text = pg_win::wide("PrismGuard: records which programs open files in the places you watch, which servers they connect to and whether they watch the keyboard.");
        let d = SERVICE_DESCRIPTIONW { lpDescription: text.as_ptr() as *mut u16 };
        ChangeServiceConfig2W(svc, SERVICE_CONFIG_DESCRIPTION, (&raw const d).cast());
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
    }
    Ok(())
}

fn uninstall(a: &Args) -> Result<(), String> {
    // SAFETY: documented calls; handles closed
    let r = unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(format!("service manager: error {} (needs administrator rights)", GetLastError()));
        }
        let svc = OpenServiceW(scm, pg_win::wide(SERVICE).as_ptr(), SERVICE_STOP | SERVICE_QUERY_STATUS | windows_sys::Win32::Storage::FileSystem::DELETE);
        let r = if svc.is_null() {
            let e = GetLastError();
            if e == ERROR_SERVICE_DOES_NOT_EXIST { Ok(()) } else { Err(format!("open: error {e}")) }
        } else {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            ControlService(svc, SERVICE_CONTROL_STOP, &mut st);
            let t = Instant::now();
            while QueryServiceStatus(svc, &mut st) != 0 && st.dwCurrentState != SERVICE_STOPPED && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(200));
            }
            let r = if DeleteService(svc) != 0 || GetLastError() == ERROR_SERVICE_MARKED_FOR_DELETE { Ok(()) } else { Err(format!("delete: error {}", GetLastError())) };
            CloseServiceHandle(svc);
            r
        };
        CloseServiceHandle(scm);
        r
    };
    // in case the process was killed: the session would otherwise go on running without a reader
    trace::stop();
    // the filters are kept by Windows: without the service nobody could take them away again
    match wall::remove_everything() {
        Ok(n) => println!("network blocks removed: {n} filter(s)"),
        Err(e) => return Err(format!("network blocks not removed: error {e:#x}")),
    }
    if a.purge && a.data.exists() {
        std::fs::remove_dir_all(&a.data).map_err(|e| format!("records not deleted: {e}"))?;
    }
    r
}

/// Asks the main loop to stop on Ctrl+C or when the window closes
unsafe extern "system" fn on_ctrl(_: u32) -> windows_sys::core::BOOL {
    ask_stop();
    1
}

fn main() {
    // DLLs by name from System32 first, never one put beside this program (pg_win::safe::harden)
    pg_win::safe::harden();
    let a = args();
    if a.blocks {
        match wall::count() {
            Ok(n) => println!("network filters: {n}"),
            Err(e) => println!("network filters: error {e:#x}"),
        }
        return;
    }
    if a.install || a.uninstall {
        let r = if a.install { install(&a) } else { uninstall(&a) };
        match r {
            Ok(()) => println!("{}: ok", if a.install { "install" } else { "uninstall" }),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if a.console {
        // SAFETY: the handler only signals a condition variable
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(on_ctrl), 1) };
        run(&a, || {
            std::thread::sleep(Duration::from_millis(300));
            for (k, v) in trace::status() {
                println!("{k}: {v}");
            }
        });
        println!("events read: {}, lost: {}", trace::EVENTS.load(Ordering::Relaxed), trace::LOST.load(Ordering::Relaxed));
        return;
    }
    let name = pg_win::wide(SERVICE);
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: name.as_ptr() as *mut u16, lpServiceProc: Some(service_main) }, SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None }];
    // SAFETY: the table lives until the dispatcher returns
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        println!("PrismGuardService runs as a Windows service. Try --console, --install or --uninstall.");
        println!("administrator rights: {}", if elevated() { "yes" } else { "no" });
    }
}
