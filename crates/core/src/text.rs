//! A text that many records share. A week of records holds a hundred thousand programs, paths, files and servers, but
//! only some thousand different ones: each is kept once (Pool), and a record only points to it.
use std::borrow::{Borrow, Cow};
use std::collections::HashSet;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, LazyLock};

/// Like a String that can't be changed; copying it is free
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Text(Arc<str>);

static EMPTY: LazyLock<Text> = LazyLock::new(|| Text(Arc::from("")));

impl Text {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for Text {
    fn default() -> Text {
        EMPTY.clone()
    }
}

impl Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Text {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Text {
    fn from(t: &str) -> Text {
        if t.is_empty() { Text::default() } else { Text(Arc::from(t)) }
    }
}

impl From<&String> for Text {
    fn from(t: &String) -> Text {
        t.as_str().into()
    }
}

impl From<String> for Text {
    fn from(t: String) -> Text {
        t.as_str().into()
    }
}

impl From<Cow<'_, str>> for Text {
    fn from(t: Cow<'_, str>) -> Text {
        t.as_ref().into()
    }
}

impl From<Text> for String {
    fn from(t: Text) -> String {
        t.as_str().to_string()
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl PartialEq<str> for Text {
    fn eq(&self, o: &str) -> bool {
        &*self.0 == o
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, o: &&str) -> bool {
        &*self.0 == *o
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, o: &String) -> bool {
        &*self.0 == o.as_str()
    }
}

/// The texts there are, each once
#[derive(Default)]
pub struct Pool(HashSet<Text>);

impl Pool {
    fn one(&mut self, t: &mut Text) {
        match self.0.get(t.as_str()) {
            Some(known) => *t = known.clone(),
            None => _ = self.0.insert(t.clone()),
        }
    }

    /// Lets these records share their texts with all others
    pub fn share(&mut self, events: &mut [crate::Event]) {
        for e in events {
            for t in [&mut e.app, &mut e.exe, &mut e.target] {
                self.one(t);
            }
        }
    }

    /// Forgets the texts no record has any more
    pub fn sweep(&mut self) {
        self.0.retain(|t| Arc::strong_count(&t.0) > 1);
        self.0.shrink_to_fit();
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Kind, Outcome};

    #[test]
    fn each_text_once() {
        let e = |at, target: &str| Event { at, app: "示例聊天".into(), exe: r"C:\Program Files\Demo\demo.exe".into(), kind: Kind::Lookup, target: target.into(), outcome: Outcome::Seen, first: false, count: 1 };
        let mut v = vec![e(1, "a.example"), e(2, "b.example"), e(3, "a.example")];
        assert!(!Arc::ptr_eq(&v[0].target.0, &v[2].target.0));
        let mut p = Pool::default();
        p.share(&mut v);
        assert!(Arc::ptr_eq(&v[0].target.0, &v[2].target.0) && Arc::ptr_eq(&v[0].exe.0, &v[1].exe.0));
        assert_eq!((p.len(), v[1].target.as_str()), (4, "b.example"));
        v.remove(1);
        p.sweep();
        assert_eq!(p.len(), 3, "b.example is gone with its record");
        assert!(v[0].target == "a.example" && v[0].target == String::from("a.example") && Text::default().is_empty());
    }
}
