//! For tests only, not shipped: writes PrismGuard settings into the data folder (PRISMGUARD_DATA), as the window would.
//!   settest [--contain <exe>]... [--grant <folder>]... [--place <name>=<folder>]... [--net] [--clipboard]
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let store = pg_store::Store::open().expect("store");
    let mut s = store.settings();
    s.notify = false;
    let after = |k: &str| a.windows(2).filter(|w| w[0] == k).map(|w| w[1].clone()).collect::<Vec<_>>();
    for p in after("--place") {
        let (n, d) = p.split_once('=').expect("name=folder");
        s.places.push(pg_core::Place::new(n, d));
    }
    for exe in after("--contain") {
        let r = s.app_mut(&exe, "");
        r.contained = true;
        r.net = a.iter().any(|x| x == "--net");
        r.clipboard = a.iter().any(|x| x == "--clipboard");
        r.grants = after("--grant");
    }
    store.save_settings(&s).expect("save");
    println!("saved: {} programs, {} protected folders", s.apps.len(), s.places.len());
}
