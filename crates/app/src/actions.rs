//! What changes protection: containers, always-protected programs, network cut-offs, folders allowed, and what
//! needs an administrator (through UAC).

use crate::home::Home;
use gpui::*;

impl Home {
    /// Always protected on or off: Windows' Image File Execution Options, written by an administrator (UAC). The
    /// program's rule follows what was done.
    pub(crate) fn set_always(&mut self, exe: String, name: String, on: bool, cx: &mut Context<Self>) {
        if self.data.demo {
            self.data.settings.app_mut(&exe, &name).always = on;
            return;
        }
        if on && pg_win::ifeo::ours(&exe) {
            self.note = Some(self.tr("PrismGuard 自己的程序不能设为始终受保护。", "PrismGuard's own programs can't be always protected."));
            return;
        }
        let done = if on { self.tr(&format!("{name} 已设为始终受保护：无论怎样启动都在保护下运行。"), &format!("{name} is now always protected: it runs under protection however it is started.")) } else { self.tr(&format!("{name} 不再始终受保护。"), &format!("{name} is no longer always protected.")) };
        let words = vec![if on { "protect" } else { "unprotect" }.to_string(), exe.clone()];
        self.note = Some(self.tr("请在 Windows 弹出的窗口里点“是”。", "Click Yes in the window Windows shows."));
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            let r = cx.background_executor().spawn(async move { crate::service::apply_why(&words) }).await;
            let _ = this.update(cx, |s, cx| {
                s.data.read_system(true);
                let now = s.data.is_guarded(&exe);
                if now == on {
                    let rule = s.data.settings.app_mut(&exe, &name);
                    rule.always = on;
                    let masked = rule.masked();
                    s.data.save();
                    // in its container from now on: a chat program with its chat history (sub.rs, contain)
                    let said = if on && !masked { s.contain(&exe, &name) } else { String::new() };
                    s.note = Some(if s.is_chat(&exe) && !said.is_empty() { format!("{done} {said}") } else { done });
                } else {
                    let why = match r {
                        Err(w) if w == "UAC" => s.tr("没有确认", "not confirmed"),
                        Err(w) => w,
                        Ok(()) => s.tr("Windows 里没有这一项", "the entry isn't in Windows"),
                    };
                    s.note = Some(if on { s.tr(&format!("{name} 未设为始终受保护：{why}"), &format!("{name} was not made always protected: {why}")) } else { s.tr(&format!("{name} 仍始终受保护：{why}"), &format!("{name} is still always protected: {why}")) });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A program's "container" switch. An always-protected program without a mask always runs in its container, so
    /// the switch stays on for it.
    pub(crate) fn toggle_contained(&mut self, exe: &str, name: &str) {
        let guarded = self.data.is_guarded(exe);
        let r = self.data.settings.app_mut(exe, name);
        if guarded && r.contained && !r.masked() {
            self.note = Some(self.tr("它设了始终受保护，所以一直在容器里。", "It's always protected, so it always runs in a container."));
            return;
        }
        if r.contained {
            r.contained = false;
            self.data.save();
        } else {
            let said = self.contain(exe, name);
            self.note = Some(said);
        }
    }

    /// Runs `PrismGuard.exe --apply <words>` elevated (UAC asks) for a change only an administrator may make
    pub(crate) fn elevated_change(&mut self, words: Vec<String>, done: String, not_done: String, cx: &mut Context<Self>) {
        self.note = Some(self.tr("请在 Windows 弹出的窗口里点“是”。", "Click Yes in the window Windows shows."));
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let r = crate::service::apply_why(&words);
                    crate::service::refresh_blocks();
                    r
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.svc_busy = None;
                s.note = Some(match r {
                    Ok(()) => done,
                    Err(w) if w == "UAC" => s.tr(&format!("{not_done}（没有确认）"), &format!("{not_done} (not confirmed)")),
                    Err(w) => s.tr(&format!("{not_done}（{w}）"), &format!("{not_done} ({w})")),
                });
                s.data.read_system(true);
                if s.data.refresh().1 {
                    s.data.rebuild();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Cuts a program off the network for the whole computer (no UAC: it only makes things stricter)
    pub(crate) fn cut_off(&mut self, exe: String, name: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let r = crate::service::block(&exe);
                    crate::service::refresh_blocks();
                    r
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.note = Some(match r {
                    Ok(()) => s.tr(&format!("{name} 已断网：无论怎样启动都无法联网。"), &format!("{name} is cut off: it can't reach the network however it is started.")),
                    Err(e) => s.tr(&format!("未断网：{e}"), &format!("Not cut off: {e}")),
                });
                if s.data.refresh().1 {
                    s.data.rebuild();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks Windows to start this program elevated, which asks the service to stop watching these folders
    pub(crate) fn unwatch(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let user = self.data.svc_status["user"].as_str().unwrap_or("").to_string();
        let mut words = vec!["unwatch".to_string(), "--user".into(), user];
        words.extend(paths);
        self.note = Some(self.tr("停止记录这个文件夹需要管理员：请在 UAC 窗口中确认。", "Stopping records for this folder needs an administrator: confirm in the UAC window."));
        cx.spawn(async move |this: WeakEntity<Home>, cx: &mut AsyncApp| {
            let ok = cx.background_executor().spawn(async move { crate::service::apply(&words) }).await;
            let _ = this.update(cx, |s, cx| {
                s.note = Some(match ok {
                    Ok(true) => s.tr("照明弹服务不再记录这个文件夹。", "The Flare service no longer records this folder."),
                    _ => s.tr("没有改，仍在记录。", "Nothing changed; still recording."),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts a program in its container. A chat program also gets its chat-history folders, without which it would
    /// start with no chats at all, your 下载 folder (where files sent and received usually are), and the network,
    /// without which it can't chat. What happened, in words.
    pub(crate) fn contain(&mut self, exe: &str, name: &str) -> String {
        let chats = self.chat_here(exe);
        let chat = self.is_chat(exe);
        let shown: Vec<String> = chats.iter().map(|f| format!("「{}」", self.nice(f))).collect();
        let mut give = chats.clone();
        let downloads = (chat && !self.data.demo).then(pg_win::downloads).filter(|d| d.is_dir()).map(|d| d.to_string_lossy().into_owned());
        give.extend(downloads.clone());
        let r = self.data.settings.app_mut(exe, name);
        r.contained = true;
        for f in &give {
            if !r.grants.iter().any(|g| g.eq_ignore_ascii_case(f)) {
                r.grants.push(f.clone());
            }
        }
        if chat {
            r.net = true;
        }
        self.data.save();
        let first = pg_core::chat_folders(exe).first().copied().unwrap_or("Tencent Files");
        // whole sentences, with and without 下载 (where files sent and received usually are)
        let dl = downloads.is_some();
        let (zh_list, en_list) = (shown.join("、"), shown.join(pg_core::i18n::sep()));
        match (chat, shown.is_empty(), dl) {
            (false, _, _) => self.tr(&format!("{name} 已关进容器，只能用你允许的文件夹。"), &format!("{name} is in a container and can use only the folders you allow.")),
            (true, true, true) if self.chats_in_settings(exe) => self.tr(
                &format!("{name} 已关进容器，能联网，能用「下载」和自己的聊天记录。"),
                &format!("{name} is in a container; it can go online and use Downloads and its chats."),
            ),
            (true, true, false) if self.chats_in_settings(exe) => self.tr(
                &format!("{name} 已关进容器，能联网，能用自己的聊天记录。"),
                &format!("{name} is in a container; it can go online and use its chats."),
            ),
            (true, false, true) => self.tr(
                &format!("{name} 已关进容器，可以联网，可以用它的聊天记录（{zh_list}）和「下载」。要在它里面粘贴，打开“可以读剪贴板”。"),
                &format!("{name} is now in a container. It may use the network, its chat history ({en_list}) and Downloads. To paste into it, turn on \"May read the clipboard\"."),
            ),
            (true, false, false) => self.tr(
                &format!("{name} 已关进容器，可以联网，可以用它的聊天记录（{zh_list}）。要在它里面粘贴，打开“可以读剪贴板”。"),
                &format!("{name} is now in a container. It may use the network and its chat history ({en_list}). To paste into it, turn on \"May read the clipboard\"."),
            ),
            (true, true, true) => self.tr(
                &format!("「文档\\{first}」里没有 {name} 的聊天记录。放到了别处的话，把那个文件夹加到允许的文件夹。"),
                &format!("{name}'s chats aren't in Documents\\{first}. If you moved them, add that folder to its allowed folders."),
            ),
            (true, true, false) => self.tr(
                &format!("「文档\\{first}」里没有 {name} 的聊天记录。放到了别处的话，把那个文件夹加到允许的文件夹。"),
                &format!("{name}'s chats aren't in Documents\\{first}. If you moved them, add that folder to its allowed folders."),
            ),
        }
    }

    /// The folder to offer a program after it was refused `target`, if it is a folder here that it may not use yet
    pub(crate) fn offer(&self, exe: &str, target: &str) -> Option<String> {
        let f = pg_core::grant_for(target)?;
        let full = match f.strip_prefix('~') {
            Some(rest) => format!("{}{rest}", self.home),
            None => f,
        };
        let rule = self.data.settings.app(exe);
        (std::path::Path::new(&full).is_dir() && !rule.is_some_and(|r| r.grants.iter().any(|g| g.eq_ignore_ascii_case(&full)))).then_some(full)
    }

    /// Adds folders this program may use and says so
    pub(crate) fn allow(&mut self, exe: &str, name: &str, folders: &[String]) {
        let r = self.data.settings.app_mut(exe, name);
        for f in folders {
            if !r.grants.iter().any(|g| g.eq_ignore_ascii_case(f)) {
                r.grants.push(f.clone());
            }
        }
        self.data.save();
        let shown: Vec<String> = folders.iter().map(|f| format!("「{}」", self.nice(f))).collect();
        self.note = Some(self.tr(&format!("已允许 {name} 用{}，下次受保护启动时生效（正开着的话先关掉）。", shown.join("、")), &format!("{name} may now use {}, from its next protected start (close it first if it is open).", shown.join(", "))));
    }
}
