//! The made-up computer a program sees with the mask on (隐匿面具, "假电脑"): its name, make and model, main board,
//! network card, graphics card, disk, and when Windows was installed. A program in a container gets one from the
//! start; which one is a choice: another one for every program (the default), one of a few common computers, one
//! filled in by hand, or the real one. crates/mask/src/ids.rs hands the answers out inside the program.
use std::collections::BTreeMap;

/// A different computer for every program
pub const AUTO: &str = "auto";
/// The one filled in by hand
pub const OWN: &str = "own";
/// No made-up computer
pub const REAL: &str = "real";

/// A computer many people have, as its maker writes it
#[derive(Debug, PartialEq)]
pub struct Model {
    pub id: &'static str,
    /// In Chinese and English
    pub called: (&'static str, &'static str),
    laptop: bool,
    maker: &'static str,
    model: &'static str,
    family: &'static str,
    sku: &'static str,
    board_maker: &'static str,
    board: &'static str,
    bios_maker: &'static str,
    bios: &'static str,
    bios_date: &'static str,
    gpu: &'static str,
    gpu_id: &'static str,
    /// The first half of the network card's address: its maker's
    oui: [u8; 3],
    disk: &'static str,
    disk_gb: u32,
}

const XE: (&str, &str) = ("Intel(R) Iris(R) Xe Graphics", r"PCI\VEN_8086&DEV_46A6&SUBSYS_00000000&REV_0C");
const UHD: (&str, &str) = ("Intel(R) UHD Graphics 770", r"PCI\VEN_8086&DEV_4680&SUBSYS_00000000&REV_0C");

pub const MODELS: [Model; 5] = [
    Model { id: "lenovo", called: ("联想笔记本", "Lenovo laptop"), laptop: true, maker: "LENOVO", model: "21CBCTO1WW", family: "ThinkPad X1 Carbon Gen 10", sku: "LENOVO_MT_21CB_BU_Think_FM_ThinkPad X1 Carbon Gen 10", board_maker: "LENOVO", board: "21CBCTO1WW", bios_maker: "LENOVO", bios: "N3AET82W (1.47 )", bios_date: "11/21/2023", gpu: XE.0, gpu_id: XE.1, oui: [0x9c, 0x2d, 0xcd], disk: "SAMSUNG MZVL2512HCJQ-00BL7", disk_gb: 512 },
    Model { id: "dell", called: ("戴尔台式机", "Dell desktop"), laptop: false, maker: "Dell Inc.", model: "OptiPlex 7000", family: "OptiPlex", sku: "0AC3", board_maker: "Dell Inc.", board: "0C1PW3", bios_maker: "Dell Inc.", bios: "1.21.0", bios_date: "03/12/2024", gpu: UHD.0, gpu_id: UHD.1, oui: [0xb0, 0x7b, 0x25], disk: "KIOXIA KBG50ZNS512G", disk_gb: 512 },
    Model { id: "hp", called: ("惠普笔记本", "HP laptop"), laptop: true, maker: "HP", model: "HP ProBook 450 15.6 inch G9 Notebook PC", family: "103C_5336AN HP ProBook", sku: "6A166EA", board_maker: "HP", board: "8A0E", bios_maker: "HP", bios: "U77 Ver. 01.12.00", bios_date: "10/30/2023", gpu: XE.0, gpu_id: XE.1, oui: [0x5c, 0x60, 0xba], disk: "WDC PC SN740 SDDPNQD-512G", disk_gb: 512 },
    Model { id: "huawei", called: ("华为笔记本", "Huawei laptop"), laptop: true, maker: "HUAWEI", model: "KLVF-XX", family: "MateBook", sku: "C233", board_maker: "HUAWEI", board: "KLVF-XX-PCB", bios_maker: "HUAWEI", bios: "1.13", bios_date: "05/18/2023", gpu: XE.0, gpu_id: XE.1, oui: [0x9c, 0x71, 0x3a], disk: "YMTC PC300-512GB-B", disk_gb: 512 },
    Model { id: "asus", called: ("华硕主板的组装机", "Self-built PC, ASUS board"), laptop: false, maker: "ASUS", model: "System Product Name", family: "To be filled by O.E.M.", sku: "SKU", board_maker: "ASUSTeK COMPUTER INC.", board: "PRIME B660M-A D4", bios_maker: "American Megatrends Inc.", bios: "2212", bios_date: "12/09/2022", gpu: UHD.0, gpu_id: UHD.1, oui: [0x50, 0xeb, 0xf6], disk: "WD Blue SN570 1TB", disk_gb: 1000 },
];

/// What can be filled in by hand: the key it is kept under, its name in Chinese and English, the longest it may be
pub const FIELDS: [(&str, &str, &str, usize); 9] = [
    ("name", "电脑名", "Computer name", 15),
    ("maker", "品牌", "Make", 40),
    ("model", "型号", "Model", 60),
    ("board", "主板型号", "Main board", 60),
    ("bios", "BIOS 版本", "BIOS version", 40),
    ("mac", "网卡地址", "Network card address", 17),
    ("gpu", "显卡", "Graphics card", 60),
    ("disk", "硬盘型号", "Disk", 40),
    ("owner", "Windows 注册用户", "Registered to", 40),
];

/// The made-up computer, every part of it
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pc {
    pub name: String,
    pub owner: String,
    pub maker: String,
    pub model: String,
    pub family: String,
    pub sku: String,
    pub board_maker: String,
    pub board: String,
    pub bios_maker: String,
    pub bios: String,
    pub bios_date: String,
    pub gpu: String,
    pub gpu_id: String,
    pub nic: String,
    pub wifi: String,
    pub mac: [u8; 6],
    pub disk: String,
    pub disk_gb: u32,
    /// How many seconds earlier than it was Windows says it was installed
    pub earlier: u32,
}

/// Steady made-up bytes: from PrismGuard's secret, how often "another one" was asked for, and the program's path, so
/// that two programs can't tell they run on the same computer
pub fn noise(secret: &[u8], turn: u32, exe: &str) -> [u8; 32] {
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut h: u128 = 0x6c62272e_07bb0142_62b82175_6295c58d;
    for b in secret.iter().copied().chain(*b"\0a made-up computer\0").chain(turn.to_le_bytes()).chain(exe.to_lowercase().bytes()).chain([0x5a; 16]) {
        h = (h ^ b as u128).wrapping_mul(PRIME);
    }
    std::array::from_fn(|_| {
        h = (h ^ 0x5a).wrapping_mul(PRIME);
        (h >> 64) as u8 ^ (h >> 101) as u8
    })
}

/// A network card's address written by hand: twelve hexadecimal digits, with or without signs between them
pub fn mac_of(t: &str) -> Option<[u8; 6]> {
    let d: Vec<u8> = t.chars().filter(|c| !matches!(c, '-' | ':' | ' ' | '.')).map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let m: [u8; 6] = (d.len() == 12).then(|| std::array::from_fn(|i| d[i * 2] << 4 | d[i * 2 + 1]))?;
    // not one that means "everyone" or "none"
    (m[0] & 1 == 0 && m != [0; 6]).then_some(m)
}

pub fn mac_text(m: [u8; 6]) -> String {
    m.map(|b| format!("{b:02X}")).join("-")
}

/// What is typed for a field as it can be used; None: it can't
pub fn checked(key: &str, t: &str) -> Option<String> {
    let max = FIELDS.iter().find(|f| f.0 == key)?.3;
    let t = t.trim();
    if t.is_empty() || t.chars().count() > max || t.chars().any(|c| c.is_control()) {
        return None;
    }
    match key {
        "mac" => mac_of(t).map(mac_text),
        // what Windows takes for a computer's name
        "name" => (t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !t.chars().all(|c| c.is_ascii_digit()) && !t.starts_with('-') && !t.ends_with('-')).then(|| t.to_uppercase()),
        _ => Some(t.to_string()),
    }
}

/// The made-up computer for a choice (one of MODELS by its id, AUTO, or OWN with what was filled in)
pub fn pc(choice: &str, own: &BTreeMap<String, String>, n: &[u8; 32]) -> Pc {
    let m = MODELS.iter().find(|m| m.id == choice).unwrap_or(&MODELS[if choice == OWN { 4 } else { n[0] as usize % MODELS.len() }]);
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ0123456789";
    let s = String::from;
    let mut p = Pc {
        name: format!("{}-{}", if m.laptop { "LAPTOP" } else { "DESKTOP" }, n[1..8].iter().map(|b| ABC[*b as usize % ABC.len()] as char).collect::<String>()),
        owner: s("User"),
        maker: s(m.maker),
        model: s(m.model),
        family: s(m.family),
        sku: s(m.sku),
        board_maker: s(m.board_maker),
        board: s(m.board),
        bios_maker: s(m.bios_maker),
        bios: s(m.bios),
        bios_date: s(m.bios_date),
        gpu: s(m.gpu),
        gpu_id: s(m.gpu_id),
        nic: s("Realtek PCIe GbE Family Controller"),
        wifi: s("Intel(R) Wi-Fi 6 AX201 160MHz"),
        mac: [m.oui[0], m.oui[1], m.oui[2], n[9], n[10], n[11]],
        disk: s(m.disk),
        disk_gb: m.disk_gb,
        // one to thirteen months
        earlier: 30 * 86400 + u32::from_le_bytes([n[12], n[13], n[14], n[15]]) % (365 * 86400),
    };
    if choice == OWN {
        for (k, v) in own {
            let Some(v) = checked(k, v) else { continue };
            match k.as_str() {
                "name" => p.name = v,
                "maker" => {
                    p.board_maker = v.clone();
                    p.maker = v;
                }
                "model" => p.model = v,
                "board" => p.board = v,
                "bios" => p.bios = v,
                "mac" => p.mac = mac_of(&v).unwrap_or(p.mac),
                "gpu" => p.gpu = v,
                "disk" => p.disk = v,
                "owner" => p.owner = v,
                _ => {}
            }
        }
    }
    p
}

impl Pc {
    /// What is shown for a field of FIELDS
    pub fn field(&self, key: &str) -> String {
        match key {
            "name" => self.name.clone(),
            "maker" => self.maker.clone(),
            "model" => if self.family.starts_with("ThinkPad") && self.model.ends_with("CTO1WW") { format!("{} ({})", self.family, self.model) } else { self.model.clone() },
            "board" => self.board.clone(),
            "bios" => self.bios.clone(),
            "mac" => mac_text(self.mac),
            "gpu" => self.gpu.clone(),
            "disk" => format!("{} ({} GB)", self.disk, self.disk_gb),
            "owner" => self.owner.clone(),
            _ => String::new(),
        }
    }

    /// What PrismGuardMask.dll is told (ids.rs), as "pc.<key>=<value>"
    pub fn items(&self) -> Vec<String> {
        let clean = |t: &str| t.replace(|c: char| c.is_control(), " ");
        [
            ("owner", &self.owner), ("maker", &self.maker), ("model", &self.model), ("family", &self.family), ("sku", &self.sku), ("boardmaker", &self.board_maker), ("board", &self.board),
            ("biosmaker", &self.bios_maker), ("bios", &self.bios), ("biosdate", &self.bios_date), ("gpu", &self.gpu), ("gpuid", &self.gpu_id), ("nic", &self.nic), ("wifi", &self.wifi), ("disk", &self.disk),
        ]
        .iter()
        .map(|(k, v)| format!("pc.{k}={}", clean(v)))
        .chain([format!("pc.diskgb={}", self.disk_gb), format!("pc.earlier={}", self.earlier)])
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_computer_for_every_program() {
        let own = BTreeMap::new();
        let (a, b) = (noise(b"made-up secret", 0, r"C:\Demo\a.exe"), noise(b"made-up secret", 0, r"C:\Demo\b.exe"));
        assert_eq!(a, noise(b"made-up secret", 0, r"c:\demo\A.EXE"));
        assert!(a != b && a != noise(b"made-up secret", 1, r"C:\Demo\a.exe") && a != noise(b"another", 0, r"C:\Demo\a.exe"));
        let (p, q) = (pc(AUTO, &own, &a), pc(AUTO, &own, &b));
        assert_eq!(p, pc(AUTO, &own, &a));
        assert!(p.name != q.name && p.mac != q.mac && p.earlier != q.earlier);
        for m in &MODELS {
            let p = pc(m.id, &own, &a);
            assert_eq!((p.maker.as_str(), p.board.as_str()), (m.maker, m.board));
            assert!(p.name.len() == 14 || p.name.len() == 15, "{}", p.name);
            assert_eq!(checked("name", &p.name).as_ref(), Some(&p.name));
            assert_eq!(p.mac[0] & 3, 0, "{}: a card's own address, for one card", m.id);
            assert!(p.earlier >= 30 * 86400 && p.earlier < 395 * 86400);
            assert!(p.items().iter().all(|i| !i.contains('\u{1f}')) && p.items().contains(&format!("pc.maker={}", m.maker)));
        }
    }

    #[test]
    fn filled_in_by_hand() {
        assert_eq!(checked("name", " my-pc "), Some("MY-PC".into()));
        for bad in ["", "我的电脑", "a_b", "1234", "-x", "abcdefghijklmnop"] {
            assert_eq!(checked("name", bad), None, "{bad}");
        }
        assert_eq!(checked("mac", "02:00-00 1122aA"), Some("02-00-00-11-22-AA".into()));
        assert!(checked("mac", "02:00:00:11:22").is_none() && checked("mac", "ff-ff-ff-ff-ff-ff").is_none() && checked("mac", "00-00-00-00-00-00").is_none());
        assert!(checked("nothing", "x").is_none() && checked("model", "a\u{1f}b").is_none());
        let own: BTreeMap<String, String> = [("name", "demo-1"), ("maker", "Example"), ("mac", "02-00-00-00-00-01"), ("bios", "")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let n = noise(b"s", 0, "x");
        let p = pc(OWN, &own, &n);
        assert_eq!((p.name.as_str(), p.maker.as_str(), p.board_maker.as_str(), p.mac), ("DEMO-1", "Example", "Example", [2, 0, 0, 0, 0, 1]));
        assert_eq!(p.bios, pc("asus", &own, &n).bios, "what isn't filled in is made up");
        assert_eq!(pc("asus", &own, &n).maker, "ASUS", "only the one filled in uses it");
    }
}
