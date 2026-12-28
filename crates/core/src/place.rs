//! The protected folders (places), and which of them holds a path.


/// A folder a person cares about, with the name shown for it
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    /// Lower case, backslashes, no trailing backslash
    pub path: String,
}

impl Place {
    pub fn new(name: &str, path: &str) -> Place {
        Place { name: name.into(), path: norm(path) }
    }
}

pub(crate) fn norm(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// The name of the innermost known place that holds `path`, if any
pub fn place_of<'a>(path: &str, places: &'a [Place]) -> Option<&'a str> {
    let p = norm(path);
    places
        .iter()
        .filter(|k| p == k.path || p.strip_prefix(&k.path).is_some_and(|r| r.starts_with('\\')))
        .max_by_key(|k| k.path.len())
        .map(|k| k.name.as_str())
}

/// The innermost known place holding `path`, and the path inside it as written ("" for the place itself)
pub fn place_file<'a>(path: &str, places: &'a [Place]) -> Option<(&'a str, String)> {
    let p = norm(path);
    let k = places.iter().filter(|k| p == k.path || p.strip_prefix(&k.path).is_some_and(|r| r.starts_with('\\'))).max_by_key(|k| k.path.len())?;
    let written = path.replace('/', "\\");
    let inside: String = written.chars().skip(k.path.chars().count()).collect();
    let inside = inside.trim_matches('\\').to_string();
    Some((k.name.as_str(), inside))
}

/// What a program may do with a place
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Allow,
    /// Ask the first time, then remember
    Ask,
    Deny,
    /// The program sees the stand-in folder or an empty one
    Mask,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub app: String,
    pub place: String,
    pub access: Access,
}

/// The rule that applies: one for this program wins over one for every program ("*"); without any, the default
pub fn access(rules: &[Rule], app: &str, place: &str, default: Access) -> Access {
    let find = |a: &str| rules.iter().rev().find(|r| r.app == a && r.place == place).map(|r| r.access);
    find(app).or_else(|| find("*")).unwrap_or(default)
}

// ---- how a record is written down (then sealed by pg-store) ----

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_inside_a_place() {
        let p = [Place::new("文档", r"C:\Users\example\Documents"), Place::new("税务资料", r"C:\Users\example\Documents\Tax\")];
        assert_eq!(place_file(r"C:\Users\example\Documents\desktop.ini", &p), Some(("文档", "desktop.ini".into())));
        assert_eq!(place_file(r"c:\users\example\documents\Tax\2025\Form.PDF", &p), Some(("税务资料", r"2025\Form.PDF".into())));
        assert_eq!(place_file(r"C:\Users\example\Documents", &p), Some(("文档", String::new())));
        assert_eq!(place_file(r"C:\Users\example\Documents2\a.txt", &p), None);
    }

    #[test]
    fn places() {
        let p = [Place::new("文档", r"C:\Users\example\Documents"), Place::new("税务资料", r"C:\Users\example\Documents\Tax\")];
        assert_eq!(place_of(r"c:\users\EXAMPLE\documents\a.txt", &p), Some("文档"));
        assert_eq!(place_of(r"C:/Users/example/Documents/Tax/2025.xlsx", &p), Some("税务资料"));
        assert_eq!(place_of(r"C:\Users\example\DocumentsOld\a.txt", &p), None);
    }

    #[test]
    fn rules() {
        let r = [
            Rule { app: "*".into(), place: "照片".into(), access: Access::Ask },
            Rule { app: "示例相册".into(), place: "照片".into(), access: Access::Allow },
        ];
        assert_eq!(access(&r, "示例相册", "照片", Access::Allow), Access::Allow);
        assert_eq!(access(&r, "示例聊天", "照片", Access::Allow), Access::Ask);
        assert_eq!(access(&r, "示例聊天", "文档", Access::Allow), Access::Allow);
    }
}
