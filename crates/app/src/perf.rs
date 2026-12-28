//! Timings for measuring (PRISMGUARD_PERF).


/// PRISMGUARD_PERF set: how long drawing and reading take, on stderr (for measuring); "all": every time, not only
/// those over a millisecond (to count how often the window is drawn)
fn perf_level() -> u8 {
    static ON: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var("PRISMGUARD_PERF").as_deref() {
        Ok("all") => 2,
        Ok(_) => 1,
        Err(_) => 0,
    })
}

pub(crate) fn perf() -> bool {
    perf_level() > 0
}

/// With PRISMGUARD_PERF: what took how long, when it took more than a millisecond
pub(crate) fn took(what: &str, since: std::time::Instant) {
    let ms = since.elapsed().as_secs_f64() * 1000.;
    if perf_level() == 2 || perf() && ms >= 1. {
        eprintln!("{what}: {ms:.1} ms");
    }
}
