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

/// A network card (or what Windows shows as one)
pub struct Card {
    /// Windows' number for it; its highest 16 bits say what kind it is (6 wired, 71 Wi-Fi, 24 the loopback)
    pub luid: u64,
    /// A real one, not a VPN's or a virtual machine's
    pub hardware: bool,
    pub up: bool,
    /// Its address (MAC) and the one it was built with, when that is another one
    pub macs: Vec<[u8; 6]>,
}

pub fn cards() -> Vec<Card> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut out = vec![];
    // SAFETY: Windows makes the table, with the number of entries it says, and frees it
    unsafe {
        if GetIfTable2(&mut t) != 0 || t.is_null() {
            return out;
        }
        for r in std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) {
            let mut macs: Vec<[u8; 6]> = vec![];
            if r.PhysicalAddressLength == 6 {
                for a in [&r.PhysicalAddress, &r.PermanentPhysicalAddress] {
                    let m: [u8; 6] = std::array::from_fn(|i| a[i]);
                    if m != [0; 6] && m != [0xff; 6] && !macs.contains(&m) {
                        macs.push(m);
                    }
                }
            }
            // the first bit: HardwareInterface
            out.push(Card { luid: r.InterfaceLuid.Value, hardware: r.InterfaceAndOperStatusFlags._bitfield & 1 != 0, up: r.OperStatus == 1, macs });
        }
        FreeMibTable(t.cast());
    }
    out
}
