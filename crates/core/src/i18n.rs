//! Languages. The text is written twice in the code, in Chinese and in English; every other language is a table
//! from the English text to its own (lang/<code>.tsv), made with tools/i18n.py. A text missing from a table stays
//! in English.
//!
//! A text made with format! is looked up by its template: "Deleted {n} files" in the table matches the English
//! "Deleted 5 files", and the 5 goes into the same hole of the translation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    Zh,
    En,
    ZhTw,
    Ja,
    Ko,
    De,
    Fr,
    Es,
    Ru,
}
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

static NOW: AtomicU8 = AtomicU8::new(0);

impl Lang {
    /// In the order the settings list them
    pub const ALL: [Lang; 9] = [Lang::Zh, Lang::ZhTw, Lang::En, Lang::Ja, Lang::Ko, Lang::De, Lang::Fr, Lang::Es, Lang::Ru];

    /// The name of the language in itself
    pub fn native(self) -> &'static str {
        match self {
            Lang::Zh => "简体中文",
            Lang::ZhTw => "繁體中文",
            Lang::En => "English",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::De => "Deutsch",
            Lang::Fr => "Français",
            Lang::Es => "Español",
            Lang::Ru => "Русский",
        }
    }

    /// How the settings file writes it
    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::ZhTw => "zh-tw",
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::De => "de",
            Lang::Fr => "fr",
            Lang::Es => "es",
            Lang::Ru => "ru",
        }
    }

    pub fn from_code(c: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code() == c)
    }

    /// The language for a Windows locale name such as "zh-CN", "zh-Hant-TW" or "de-AT"; English when none fits
    pub fn of_locale(name: &str) -> Lang {
        let n = name.to_ascii_lowercase();
        let first = n.split('-').next().unwrap_or("");
        match first {
            "zh" if ["-tw", "-hk", "-mo", "-hant"].iter().any(|t| n.contains(t)) => Lang::ZhTw,
            "zh" => Lang::Zh,
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            "es" => Lang::Es,
            "ru" => Lang::Ru,
            _ => Lang::En,
        }
    }

    pub fn is_zh(self) -> bool {
        self == Lang::Zh
    }

    /// The font family that draws this language best on Windows 11
    pub fn font(self) -> &'static str {
        match self {
            Lang::Zh => "Microsoft YaHei UI",
            Lang::ZhTw => "Microsoft JhengHei UI",
            Lang::Ja => "Yu Gothic UI",
            Lang::Ko => "Malgun Gothic",
            _ => "Segoe UI Variable Text",
        }
    }

    /// The table of a language other than Chinese and English
    fn source(self) -> &'static str {
        match self {
            Lang::ZhTw => include_str!("../lang/zh-tw.tsv"),
            Lang::Ja => include_str!("../lang/ja.tsv"),
            Lang::Ko => include_str!("../lang/ko.tsv"),
            Lang::De => include_str!("../lang/de.tsv"),
            Lang::Fr => include_str!("../lang/fr.tsv"),
            Lang::Es => include_str!("../lang/es.tsv"),
            Lang::Ru => include_str!("../lang/ru.tsv"),
            Lang::Zh | Lang::En => "",
        }
    }
}

/// The language the texts are given in from now on (the whole program shares it)
pub fn set(l: Lang) {
    NOW.store(Lang::ALL.iter().position(|x| *x == l).unwrap_or(0) as u8, Ordering::Relaxed);
}

pub fn now() -> Lang {
    Lang::ALL.get(NOW.load(Ordering::Relaxed) as usize).copied().unwrap_or_default()
}

/// What goes between the items of a list of names in the language now in use (the English one for every
/// language whose tables carry "{a}, {b}" lists)
pub fn sep() -> &'static str {
    match now() {
        Lang::Zh | Lang::ZhTw | Lang::Ja => "、",
        _ => ", ",
    }
}

/// The text in the language now in use
pub fn tr(zh: &str, en: &str) -> String {
    match now() {
        Lang::Zh => zh.to_string(),
        Lang::En => en.to_string(),
        l => to(l, en),
    }
}

/// An English text in the language now in use, Chinese apart (the caller wrote that already)
pub fn te(en: &str) -> String {
    te_in(now(), en)
}

/// te in a given language
pub fn te_in(l: Lang, en: &str) -> String {
    match l {
        Lang::Zh | Lang::En => en.to_string(),
        l => to(l, en),
    }
}

/// An English template with named holes, filled in, in the language now in use (Chinese apart):
/// `tf("{app} opened {files}", &[("app", a), ("files", f)])`
pub fn tf(en: &str, args: &[(&str, &str)]) -> String {
    tf_in(now(), en, args)
}

/// tf in a given language
pub fn tf_in(l: Lang, en: &str, args: &[(&str, &str)]) -> String {
    let t = if matches!(l, Lang::Zh | Lang::En) { en } else { table(l).exact.get(en).copied().unwrap_or(en) };
    fill(t, &|name| args.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string()))
}

struct Template {
    /// The fixed pieces around the holes: one more than the holes
    pieces: Vec<&'static str>,
    names: Vec<&'static str>,
    to: &'static str,
    /// How much fixed text it has: the template with more wins when two match
    weight: usize,
}

struct Table {
    exact: HashMap<&'static str, &'static str>,
    templates: Vec<Template>,
}

/// One line of a table: the escapes \t \n \\ undone
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// The holes of a template, in order: "{n}" gives "n"; text in braces that isn't a plain name is not a hole
pub fn holes(t: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut pieces, mut names) = (vec![], vec![]);
    let mut from = 0;
    let mut i = 0;
    let b = t.as_bytes();
    while i < b.len() {
        if b[i] == b'{'
            && let Some(len) = t[i + 1..].find('}')
        {
            let name = &t[i + 1..i + 1 + len];
            if !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                pieces.push(&t[from..i]);
                names.push(name);
                i += len + 2;
                from = i;
                continue;
            }
        }
        i += 1;
    }
    pieces.push(&t[from..]);
    (pieces, names)
}

fn table(l: Lang) -> &'static Table {
    static TABLES: [OnceLock<Table>; 9] = [const { OnceLock::new() }; 9];
    let i = Lang::ALL.iter().position(|x| *x == l).unwrap_or(0);
    TABLES[i].get_or_init(|| {
        let mut exact = HashMap::new();
        let mut templates = vec![];
        for line in l.source().lines() {
            let Some((k, v)) = line.split_once('\t') else { continue };
            if k.is_empty() || k.starts_with('#') || v.is_empty() {
                continue;
            }
            let (k, v): (&'static str, &'static str) = (Box::leak(unescape(k).into_boxed_str()), Box::leak(unescape(v).into_boxed_str()));
            exact.insert(k, v);
            let (pieces, names) = holes(k);
            let weight: usize = pieces.iter().map(|p| p.trim().chars().count()).sum();
            // a template made only of holes would match anything; one with two holes side by side can't be split
            if !names.is_empty() && weight >= 1 && pieces[1..pieces.len() - 1].iter().all(|p| !p.is_empty()) {
                templates.push(Template { pieces, names, to: v, weight });
            }
        }
        templates.sort_by(|a, b| b.weight.cmp(&a.weight));
        Table { exact, templates }
    })
}

/// The values of the holes, if `s` was made from these pieces
fn grab<'a>(pieces: &[&str], s: &'a str) -> Option<Vec<&'a str>> {
    let mut rest = s.strip_prefix(pieces[0])?;
    let mut out = Vec::with_capacity(pieces.len() - 1);
    let last = pieces.len() - 1;
    for (i, p) in pieces.iter().enumerate().skip(1) {
        if i == last {
            out.push(rest.strip_suffix(p)?);
        } else {
            let at = rest.find(p)?;
            out.push(&rest[..at]);
            rest = &rest[at + p.len()..];
        }
    }
    Some(out)
}

fn fill(t: &str, value: &dyn Fn(&str) -> Option<String>) -> String {
    let (pieces, names) = holes(t);
    let mut out = String::with_capacity(t.len() + 16);
    for (i, p) in pieces.iter().enumerate() {
        out += p;
        if let Some(n) = names.get(i) {
            match value(n) {
                Some(v) => out += &v,
                None => {
                    out.push('{');
                    out += n;
                    out.push('}');
                }
            }
        }
    }
    out
}

/// An English text in language `l`: as the table has it, or made from one of its templates, or left in English
fn to(l: Lang, en: &str) -> String {
    let t = table(l);
    if let Some(v) = t.exact.get(en) {
        return v.to_string();
    }
    thread_local! {
        static SEEN: RefCell<HashMap<(Lang, String), String>> = RefCell::new(HashMap::new());
    }
    if let Some(v) = SEEN.with(|s| s.borrow().get(&(l, en.to_string())).cloned()) {
        return v;
    }
    let mut out = en.to_string();
    for tpl in &t.templates {
        if let Some(vals) = grab(&tpl.pieces, en) {
            out = fill(tpl.to, &|name| tpl.names.iter().position(|n| *n == name).map(|i| vals[i].to_string()));
            break;
        }
    }
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        // the counts in the texts change all the time: start over now and then rather than grow without end
        if s.len() > 20_000 {
            s.clear();
        }
        s.insert((l, en.to_string()), out.clone());
    });
    out
}

/// Every language's table against the list of English texts in the code (lang/keys.tsv): what is missing, and
/// translations whose holes don't match. For the tests and tools/i18n.py.
pub fn check(keys: &str) -> Vec<String> {
    let mut bad = vec![];
    let keys: Vec<String> = keys.lines().filter_map(|l| l.split('\t').next()).filter(|k| !k.is_empty() && !k.starts_with('#')).map(unescape).collect();
    for l in Lang::ALL.into_iter().filter(|l| !matches!(l, Lang::Zh | Lang::En)) {
        let t = table(l);
        let mut missing = 0;
        for k in &keys {
            match t.exact.get(k.as_str()) {
                None => missing += 1,
                Some(v) => {
                    let (mut a, mut b) = (holes(k).1, holes(v).1);
                    a.sort();
                    b.sort();
                    if a != b {
                        bad.push(format!("{}: holes differ: {k:?} -> {v:?}", l.code()));
                    }
                }
            }
        }
        if missing > 0 {
            bad.push(format!("{}: {missing} of {} texts missing", l.code(), keys.len()));
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_take_their_values_along() {
        let (pieces, names) = holes("Deleted {n} files in {place}.");
        assert_eq!(names, ["n", "place"]);
        assert_eq!(grab(&pieces, "Deleted 5 files in 示例文档."), Some(vec!["5", "示例文档"]));
        assert_eq!(grab(&pieces, "Deleted 5 folders in 示例文档."), None);
        let v = fill("「{place}」から {n} 個のファイルを削除しました。", &|n| match n {
            "n" => Some("5".into()),
            "place" => Some("示例文档".into()),
            _ => None,
        });
        assert_eq!(v, "「示例文档」から 5 個のファイルを削除しました。");
        assert!(holes("{x:?} and {}").1.is_empty());
    }

    #[test]
    fn locales() {
        assert_eq!(Lang::of_locale("zh-CN"), Lang::Zh);
        assert_eq!(Lang::of_locale("zh-Hant-TW"), Lang::ZhTw);
        assert_eq!(Lang::of_locale("zh-HK"), Lang::ZhTw);
        assert_eq!(Lang::of_locale("de-AT"), Lang::De);
        assert_eq!(Lang::of_locale("pt-BR"), Lang::En);
        for l in Lang::ALL {
            assert_eq!(Lang::from_code(l.code()), Some(l));
        }
    }

    #[test]
    fn every_table_has_every_text() {
        let bad = check(include_str!("../lang/keys.tsv"));
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
