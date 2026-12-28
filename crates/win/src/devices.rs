//! Camera, microphone and location: which programs Windows says used them.

use crate::{Key, describe};
use windows_sys::Win32::System::Registry::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    Camera,
    Microphone,
    Location,
}

impl Device {
    pub const ALL: [Device; 3] = [Device::Camera, Device::Microphone, Device::Location];

    fn key(self) -> &'static str {
        match self {
            Device::Camera => "webcam",
            Device::Microphone => "microphone",
            Device::Location => "location",
        }
    }
}

pub const CONSENT: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceUse {
    pub device: Device,
    /// The key Windows keeps it under: a Store app's package name, or a program path
    pub id: String,
    pub exe: String,
    pub name: String,
    /// Seconds since 1970; 0 when never
    pub start: u64,
    pub stop: u64,
}

impl DeviceUse {
    pub fn in_use(&self) -> bool {
        self.start != 0 && self.stop < self.start
    }
}

pub fn unix_of_filetime(ft: u64) -> u64 {
    ft.saturating_sub(116_444_736_000_000_000) / 10_000_000
}

/// The last use of each device by each program, as Windows itself records it (only the most recent one is kept)
pub fn devices() -> Vec<DeviceUse> {
    let mut out = vec![];
    for d in Device::ALL {
        let Some(k) = Key::open(HKEY_CURRENT_USER, &format!(r"{CONSENT}\{}", d.key())) else { continue };
        let mut add = |sub: &Key, id: String, exe: String, name: String| {
            let (start, stop) = (sub.qword("LastUsedTimeStart").map(unix_of_filetime).unwrap_or(0), sub.qword("LastUsedTimeStop").map(unix_of_filetime).unwrap_or(0));
            if start != 0 {
                out.push(DeviceUse { device: d, id, exe, name, start, stop });
            }
        };
        for s in k.subkeys() {
            if s == "NonPackaged" {
                let Some(np) = Key::open(k.raw(), "NonPackaged") else { continue };
                for p in np.subkeys() {
                    if let Some(sub) = Key::open(np.raw(), &p) {
                        let exe = p.replace('#', "\\");
                        let name = describe(&exe);
                        add(&sub, p, exe, name);
                    }
                }
            } else if let Some(sub) = Key::open(k.raw(), &s) {
                let name = s.split('_').next().unwrap_or(&s).to_string();
                add(&sub, s.clone(), s, name);
            }
        }
    }
    out
}
