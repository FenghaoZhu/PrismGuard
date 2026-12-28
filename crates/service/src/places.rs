//! Which watched place a file the kernel names belongs to. The kernel writes paths as \Device\HarddiskVolume3\...; the
//! places are turned into that form once, so that each file event costs a few comparisons of UTF-16 text and nothing
//! is allocated unless the file lies in a place.

/// One watched folder of one user
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    /// The SID of the user who asked to watch it; records go to that user
    pub owner: String,
    pub name: String,
    /// As people write it, C:\Users\...
    pub path: String,
    /// \device\harddiskvolume3\users\..., lower case (ASCII letters only: the kernel compares the rest as given)
    dev: Vec<u16>,
}

#[derive(Default)]
pub struct Places {
    /// Longest first, so that a place inside another place wins
    list: Vec<Watch>,
}

pub fn lower(c: u16) -> u16 {
    if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c }
}

pub fn starts_with_ci(hay: &[u16], prefix: &[u16]) -> bool {
    hay.len() >= prefix.len() && hay.iter().zip(prefix).all(|(a, b)| lower(*a) == *b)
}

fn wide_lower(s: &str) -> Vec<u16> {
    s.encode_utf16().map(lower).collect()
}

/// "C:\a\b\" → device form, using the drive table (drive "c:" → "\device\harddiskvolume3")
pub fn to_device(path: &str, drives: &[(String, String)]) -> Option<Vec<u16>> {
    let p = path.trim_end_matches('\\');
    let (drive, rest) = p.split_at_checked(2)?;
    let dev = drives.iter().find(|(d, _)| d.eq_ignore_ascii_case(drive))?;
    let mut v = wide_lower(&dev.1);
    v.extend(wide_lower(rest));
    Some(v)
}

/// Device form → "C:\..." (for the paths of programs)
pub fn to_drive(path: &[u16], drives: &[(String, String)]) -> String {
    for (d, dev) in drives {
        let pre = wide_lower(dev);
        if starts_with_ci(path, &pre) && path.get(pre.len()).is_none_or(|&c| c == b'\\' as u16) {
            return format!("{}{}", d.to_uppercase(), String::from_utf16_lossy(&path[pre.len()..]));
        }
    }
    String::from_utf16_lossy(path)
}

impl Places {
    pub fn build(entries: &[(String, pg_core::Place)], drives: &[(String, String)]) -> Places {
        let mut list: Vec<Watch> = entries
            .iter()
            .filter_map(|(owner, p)| Some(Watch { owner: owner.clone(), name: p.name.clone(), path: p.path.clone(), dev: to_device(&p.path, drives)? }))
            .collect();
        list.sort_by(|a, b| b.dev.len().cmp(&a.dev.len()));
        Places { list }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The places a file path lies strictly inside (the folder itself doesn't count: file dialogs and folder views open
    /// it all the time), one per owner, innermost first; with the length of the matched prefix
    pub fn find<'a>(&'a self, path: &[u16], out: &mut Vec<(&'a Watch, usize)>) {
        out.clear();
        for w in &self.list {
            if path.len() > w.dev.len() + 1 && path[w.dev.len()] == b'\\' as u16 && starts_with_ci(path, &w.dev) && !out.iter().any(|(o, _)| o.owner == w.owner) {
                out.push((w, w.dev.len()));
            }
        }
    }
}

/// The first "\Device\..." text in an event's data, as UTF-16 up to its end. The kernel's file and process events end
/// with the path, so this finds it whatever comes before it in each version of the event.
pub fn device_path<'a>(data: &[u8], buf: &'a mut Vec<u16>) -> Option<&'a [u16]> {
    const PAT: [u8; 16] = [b'\\', 0, b'D', 0, b'e', 0, b'v', 0, b'i', 0, b'c', 0, b'e', 0, b'\\', 0];
    let start = data.windows(PAT.len()).position(|w| w == PAT)?;
    buf.clear();
    for c in data[start..].chunks_exact(2) {
        let u = u16::from_le_bytes([c[0], c[1]]);
        if u == 0 {
            break;
        }
        buf.push(u);
    }
    Some(&buf[..])
}

/// Strings of UTF-16 in an event's data, from `at` up to the zero: (text, offset after the zero)
pub fn utf16_at(data: &[u8], at: usize) -> Option<(String, usize)> {
    let mut v = vec![];
    let mut o = at;
    while o + 1 < data.len() {
        let u = u16::from_le_bytes([data[o], data[o + 1]]);
        o += 2;
        if u == 0 {
            return Some((String::from_utf16_lossy(&v), o));
        }
        v.push(u);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_core::Place;

    fn drives() -> Vec<(String, String)> {
        vec![("c:".into(), r"\Device\HarddiskVolume3".into()), ("d:".into(), r"\Device\HarddiskVolume5".into())]
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn files_fall_in_their_place() {
        let me = "S-1-5-21-1-2-3-1001".to_string();
        let other = "S-1-5-21-1-2-3-1002".to_string();
        let p = Places::build(
            &[
                (me.clone(), Place::new("文档", r"C:\Users\example\Documents")),
                (me.clone(), Place::new("税务", r"C:\Users\example\Documents\税务")),
                (other.clone(), Place::new("Docs", r"C:\Users\example\Documents")),
                (me.clone(), Place::new("照片", r"E:\Photos")),
            ],
            &drives(),
        );
        let mut out = vec![];
        p.find(&w(r"\Device\HarddiskVolume3\Users\Example\DOCUMENTS\税务\2025.xlsx"), &mut out);
        let got: Vec<(&str, &str)> = out.iter().map(|(x, _)| (x.owner.as_str(), x.name.as_str())).collect();
        assert_eq!(got, vec![(me.as_str(), "税务"), (other.as_str(), "Docs")], "innermost place, one per owner");
        p.find(&w(r"\Device\HarddiskVolume3\Users\example\Documents"), &mut out);
        assert!(out.is_empty(), "the folder itself");
        p.find(&w(r"\Device\HarddiskVolume3\Users\example\DocumentsOld\a.txt"), &mut out);
        assert!(out.is_empty(), "a folder that only starts the same");
        p.find(&w(r"\Device\HarddiskVolume5\Users\example\Documents\a.txt"), &mut out);
        assert!(out.is_empty(), "another drive");
        assert_eq!(p.list.len(), 3, "a place on a drive that isn't there is left out");
    }

    #[test]
    fn paths_in_event_data() {
        let mut data = vec![0u8; 13];
        data.extend(r"\Device\HarddiskVolume3\Users\x\a.txt".encode_utf16().flat_map(u16::to_le_bytes));
        data.extend([0, 0, 7, 7]);
        let mut buf = vec![];
        let p = device_path(&data, &mut buf).unwrap().to_vec();
        assert_eq!(String::from_utf16_lossy(&p), r"\Device\HarddiskVolume3\Users\x\a.txt");
        assert_eq!(to_drive(&p, &drives()), r"C:\Users\x\a.txt");
        assert!(device_path(&[1, 2, 3], &mut buf).is_none());
        let s: Vec<u8> = "名字".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        assert_eq!(utf16_at(&s, 0), Some(("名字".to_string(), 6)));
    }
}
