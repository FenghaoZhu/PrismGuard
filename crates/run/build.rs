// mxc-sdk's own build script picks Microsoft's signed telemetry component for Windows
// release builds unless MXC_TELEMETRY_COMPONENT_PATH is set and empty. Refuse to build
// otherwise, so a build from outside the repository (where .cargo/config.toml does not
// apply) cannot produce a program that reports to Microsoft.
fn main() {
    println!("cargo::rerun-if-env-changed=MXC_TELEMETRY_COMPONENT_PATH");
    match std::env::var_os("MXC_TELEMETRY_COMPONENT_PATH") {
        Some(v) if v.is_empty() => {}
        _ => panic!("MXC_TELEMETRY_COMPONENT_PATH must be set and empty; build from inside the repository"),
    }
}
