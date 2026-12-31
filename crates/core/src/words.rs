//! How records are told to a person: one sentence per line, programs by the names people know them by.

use crate::i18n;
use crate::record::{Kind, Line, Outcome};
use crate::{Lang, file_name};

/// A target as words for people: "~\\…" (a file or folder in your user folder, as records write it) becomes
/// "用户文件夹\\…" / "your user folder\\…"
pub fn shown_target(t: &str, lang: Lang) -> String {
    if t == crate::PROXY {
        return if lang == Lang::Zh { "本机代理".to_string() } else { i18n::te_in(lang, "the proxy on this computer") };
    }
    let home = if lang == Lang::Zh { "用户文件夹".to_string() } else { i18n::te_in(lang, "your user folder") };
    match t.strip_prefix('~') {
        Some("") => home.to_string(),
        Some(rest) if rest.starts_with('\\') => format!("{home}{rest}"),
        _ => t.to_string(),
    }
}

/// The line as a sentence a person without technical knowledge can read
pub fn sentence(l: &Line, lang: Lang) -> String {
    let shown = shown_name(&l.app, &l.exe, lang);
    let target = shown_target(&l.target, lang);
    let (app, t, n) = (&shown, &target, l.count);
    // files by name: one or two of them, or how many and the first three
    let names: Vec<&str> = l.files.iter().map(|f| file_name(f)).collect();
    let nf = l.files.len();
    // the count of times only says something when it isn't spread over several files
    let n = if nf > 1 { 1 } else { n };
    match lang {
        Lang::Zh => {
            let times = if n > 1 { format!(" {n} 次") } else { String::new() };
            let files = match (nf, l.more) {
                (0, _) => "文件".to_string(),
                (1 | 2, false) => names.join("、"),
                (1 | 2, true) => format!("{} 等文件", names.join("、")),
                (_, more) => format!("{}{nf} 个文件（{} 等）", if more { "超过 " } else { "" }, names[..3].join("、")),
            };
            let what = match l.kind {
                Kind::Open => format!("打开了「{t}」里的{files}"),
                Kind::Read => format!("读取了「{t}」里的{files}"),
                Kind::Write => format!("修改了「{t}」里的{files}"),
                Kind::Delete => format!("删除了「{t}」里的{files}"),
                Kind::Clipboard => format!("读取了剪贴板（内容来自 {t}）"),
                Kind::Connect if t.is_empty() => "联网了".into(),
                Kind::Connect => format!("连接了 {t}"),
                Kind::Start => format!("启动了 {t}"),
                Kind::Keyboard => "在监听整个系统的键盘输入".into(),
                Kind::Camera => "使用了摄像头".into(),
                Kind::Microphone => "使用了麦克风".into(),
                Kind::Location => "获取了位置".into(),
                Kind::Lookup => format!("查询了网址 {t}"),
                Kind::Autostart => format!("被加入了开机自动启动（{t}）"),
                Kind::Protected => "在保护下启动了（只能用允许的文件夹）".into(),
                Kind::Mask => "戴着隐匿面具启动了（给它看替身和假数据）".into(),
            };
            match l.outcome {
                Outcome::Seen => format!("{app} {what}{times}"),
                Outcome::Blocked if l.kind == Kind::Protected => format!("已拦下：{app} 没经过 PrismGuard 就启动了，已改为受保护启动{times}"),
                Outcome::Blocked => format!("已拦截：{app} 想要{}{times}", what.replacen("了", "", 1)),
                Outcome::Masked => format!("{app} {what}{times}，拿到的是假数据"),
            }
        }
        _ => {
            // English, or English templates in the tables of the other languages
            let tf = |en: &str, args: &[(&str, &str)]| i18n::tf_in(lang, en, args);
            let (ns, nfs) = (n.to_string(), nf.to_string());
            let times = if n > 1 { tf(" {n} times", &[("n", &ns)]) } else { String::new() };
            let files = match (nf, l.more) {
                (0, _) => tf("files", &[]),
                (1, false) => names[0].to_string(),
                (2, false) => tf("{a} and {b}", &[("a", &names[0]), ("b", &names[1])]),
                (1 | 2, true) => tf("{names} and other files", &[("names", &names.join(", "))]),
                (_, true) => tf("more than {n} files ({names}, …)", &[("n", &nfs), ("names", &names[..3].join(", "))]),
                (_, false) => tf("{n} files ({names}, …)", &[("n", &nfs), ("names", &names[..3].join(", "))]),
            };
            let a: &[(&str, &str)] = &[("files", &files), ("t", &t)];
            let (did, want) = match l.kind {
                Kind::Open => (tf("opened {files} in {t}", a), tf("open {files} in {t}", a)),
                Kind::Read => (tf("read {files} in {t}", a), tf("read {files} from {t}", a)),
                Kind::Write => (tf("changed {files} in {t}", a), tf("change {files} in {t}", a)),
                Kind::Delete => (tf("deleted {files} in {t}", a), tf("delete {files} in {t}", a)),
                Kind::Clipboard => (tf("read the clipboard (copied from {t})", a), tf("read the clipboard", a)),
                Kind::Connect if t.is_empty() => (tf("went online", a), tf("go online", a)),
                Kind::Connect => (tf("connected to {t}", a), tf("connect to {t}", a)),
                Kind::Start => (tf("started {t}", a), tf("start {t}", a)),
                Kind::Keyboard => (tf("is watching every key pressed", a), tf("watch every key pressed", a)),
                Kind::Camera => (tf("used the camera", a), tf("use the camera", a)),
                Kind::Microphone => (tf("used the microphone", a), tf("use the microphone", a)),
                Kind::Location => (tf("asked for the location", a), tf("get the location", a)),
                Kind::Lookup => (tf("looked up {t}", a), tf("look up {t}", a)),
                Kind::Autostart => (tf("was set to start with Windows ({t})", a), tf("start with Windows", a)),
                Kind::Protected => (tf("was started under protection (only allowed folders)", a), tf("start", a)),
                Kind::Mask => (tf("was started wearing the mask (stand-ins and made-up data)", a), tf("start", a)),
            };
            let b: &[(&str, &str)] = &[("app", &app), ("did", &did), ("want", &want), ("times", &times)];
            match l.outcome {
                Outcome::Seen => tf("{app} {did}{times}", b),
                Outcome::Blocked if l.kind == Kind::Protected => tf("Stopped: {app} started without PrismGuard and was started again under protection{times}", b),
                Outcome::Blocked => tf("Blocked: {app} tried to {want}{times}", b),
                Outcome::Masked => tf("{app} {did}{times} and got made-up data", b),
            }
        }
    }
}

/// A program PrismGuard couldn't put a name to (it had ended before it could be looked up) is written down as
/// "#<process id>" without a path: the process id
pub fn unidentified<'a>(app: &'a str, exe: &str) -> Option<&'a str> {
    let n = app.strip_prefix('#')?;
    (exe.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

/// The name a program is shown by
pub fn shown_name(app: &str, exe: &str, lang: Lang) -> String {
    match (unidentified(app, exe), lang) {
        (Some(n), Lang::Zh) => format!("认不出的程序（进程 {n}）"),
        (Some(n), _) => i18n::tf_in(lang, "Unidentified program (process {n})", &[("n", &n.to_string())]),
        (None, _) => app.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn targets_for_people() {
        assert_eq!(shown_target(r"~\AppData\Roaming\Demo", Lang::Zh), r"用户文件夹\AppData\Roaming\Demo");
        assert_eq!(shown_target("~", Lang::En), "your user folder");
        assert_eq!(shown_target("照片", Lang::Zh), "照片");
        assert_eq!(shown_target("~demo", Lang::Zh), "~demo");
        assert_eq!(shown_target(crate::PROXY, Lang::Zh), "本机代理");
        assert_eq!(chat_folders(r"C:\Program Files\Tencent\QQNT\QQ.exe"), &["Tencent Files"]);
        assert_eq!(chat_folders(r"D:\Apps\Weixin\Weixin.exe"), &["WeChat Files", "xwechat_files"]);
        assert!(chat_folders(r"C:\Program Files\Demo\demo.exe").is_empty());
        assert!(chat_program(r"C:\Program Files (x86)\DingDing\DingtalkLauncher.exe") && chat_program(r"D:\Apps\Weixin\Weixin.exe"));
        assert!(!chat_program(r"C:\Program Files\Demo\demo.exe"));
        assert_eq!(real_program(r"D:\Apps\DingDing\DingtalkLauncher.exe").as_deref(), Some(r"D:\Apps\DingDing\main\current\DingTalk.exe"));
        assert_eq!(real_program(r"D:\Apps\Weixin\Weixin.exe"), None);
    }

    #[test]
    fn sentences() {
        // files in one place make one line that names them; older records without files still group
        let ev = |at, t: &str| Event { at, app: "示例阅读器".into(), exe: r"C:\Demo\reader.exe".into(), kind: Kind::Open, target: t.into(), outcome: Outcome::Seen, first: at == 100, count: 1 };
        let g = group(&[ev(100, &file_target("下载", r"甲\示例一.pdf")), ev(101, &file_target("下载", "示例二.pdf")), ev(102, &file_target("下载", "示例二.pdf"))], 60);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].files.len(), g[0].count, g[0].new), (2, 3, true));
        assert_eq!(sentence(&g[0], Lang::Zh), "示例阅读器 打开了「下载」里的示例一.pdf、示例二.pdf");
        assert_eq!(sentence(&g[0], Lang::En), "示例阅读器 opened 示例一.pdf and 示例二.pdf in 下载");
        let many: Vec<Event> = (0..5).map(|i| ev(100 + i, &file_target("下载", &format!("示例{i}.pdf")))).chain([ev(110, "下载")]).collect();
        let g = group(&many, 60);
        assert_eq!(sentence(&g[0], Lang::Zh), "示例阅读器 打开了「下载」里的超过 5 个文件（示例0.pdf、示例1.pdf、示例2.pdf 等）");
        let old = group(&[ev(100, "下载"), ev(101, "下载")], 60);
        assert_eq!(sentence(&old[0], Lang::Zh), "示例阅读器 打开了「下载」里的文件 2 次");
        assert_eq!(split_target("下载"), ("下载", None));
        assert_eq!(file_name(r"甲\示例一.pdf"), "示例一.pdf");
        let l = |kind, target: &str, outcome, count| Line { app: "示例聊天".into(), exe: Default::default(), kind, target: target.into(), outcome, count, first: 0, last: 0, new: false, files: vec![], more: false };
        assert_eq!(sentence(&l(Kind::Read, "文档", Outcome::Seen, 3), Lang::Zh), "示例聊天 读取了「文档」里的文件 3 次");
        assert_eq!(sentence(&l(Kind::Open, "照片", Outcome::Blocked, 7), Lang::Zh), "已拦截：示例聊天 想要打开「照片」里的文件 7 次");
        assert_eq!(sentence(&l(Kind::Clipboard, "记事本", Outcome::Seen, 1), Lang::Zh), "示例聊天 读取了剪贴板（内容来自 记事本）");
        assert_eq!(sentence(&l(Kind::Read, "浏览器资料", Outcome::Masked, 1), Lang::Zh), "示例聊天 读取了「浏览器资料」里的文件，拿到的是假数据");
        let mut x = l(Kind::Open, "Pictures", Outcome::Blocked, 7);
        x.app = "Demo Chat".into();
        assert_eq!(sentence(&x, Lang::En), "Blocked: Demo Chat tried to open files in Pictures 7 times");
        assert_eq!(sentence(&l(Kind::Lookup, "files.example.com", Outcome::Seen, 2), Lang::Zh), "示例聊天 查询了网址 files.example.com 2 次");
        assert_eq!(sentence(&l(Kind::Autostart, "启动文件夹", Outcome::Seen, 1), Lang::Zh), "示例聊天 被加入了开机自动启动（启动文件夹）");
        assert_eq!(sentence(&l(Kind::Connect, "", Outcome::Blocked, 4), Lang::Zh), "已拦截：示例聊天 想要联网 4 次");
        assert_eq!(sentence(&l(Kind::Connect, "files.example.com", Outcome::Blocked, 1), Lang::Zh), "已拦截：示例聊天 想要连接 files.example.com");
        assert_eq!(sentence(&l(Kind::Mask, "", Outcome::Seen, 1), Lang::Zh), "示例聊天 戴着隐匿面具启动了（给它看替身和假数据）");
    }
}
