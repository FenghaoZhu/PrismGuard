<p align="center"><img src="crates/app/assets/prismguard.svg" width="112" alt="PrismGuard"></p>

<h1 align="center">PrismGuard</h1>

<p align="center"><a href="README.md">English</a> | <b>简体中文</b></p>

看清电脑上的软件在偷偷做什么，并且拦住它们。只支持 Windows 11。

- **照明弹**：哪个软件读了你的剪贴板、去了哪些网站、动了哪些文件、用了摄像头或麦克风、偷偷开机自启，都写成一句话给你看。
- **拦截网**：把你不放心的软件关起来，它只能用你允许的文件夹，也可以不让它联网。它默认就戴着面具。
- **隐匿面具**：给软件看假的文件夹和一台假电脑，可以挑一台，也可以自己填。

记录只存在你自己的电脑上，并且加密，从不上传。界面支持简体中文、繁體中文、English、日本語、한국어、Deutsch、Français、Español、Русский。

## 看看样子

以下截图里的程序和记录都是虚构的示例数据。

![概览](screenshots/overview-zh.png)

照明弹：今天各类行为一目了然，点一块看这一类的全部记录。

![照明弹](screenshots/flare-zh.png)

流图：每个程序连去了哪些网站，线越粗次数越多。

![流图](screenshots/flow-zh.png)

拦截网：拦下了什么、是哪个程序。

![拦截网](screenshots/net-zh.png)

## 下载和使用

1. 打开 [Releases](https://github.com/FenghaoZhu/PrismGuard/releases)，下载 `PrismGuardSetup-<版本>.exe`，双击后点“安装”。（也可以下载 zip，解压后双击 `PrismGuard.exe`。）
2. 打开后 PrismGuard 会在右下角托盘里运行，关掉窗口也照样记录。
3. 想关起来某个软件：在“拦截网”里添加它，以后从 PrismGuard 或它的桌面快捷方式启动。

第一次打开如果出现“Windows 已保护你的电脑”，点“更多信息”，再点“仍要运行”。带 🛡 的按钮会请 Windows 确认，点“是”即可。

## 更新

安装版每天最多问一次 GitHub 有没有新版本，有就在概览顶部提示，点“更新”自动下载、核对、安装并重新打开。只连 GitHub，不发送任何记录；不想要可以在“设置”的“更新”里关掉。绿色版（zip）不检查更新。

## 许可证

[PolyForm Noncommercial 1.0.0](LICENSE)：可以免费用于非商业目的，**禁止商业使用**（另获作者许可除外），以英文原文为准。

## 开发者

需要 Rust 和 Visual Studio C++ 生成工具：`cargo build --release`、`cargo test`；`tools/release.py` 打包，`tools/i18n.py` 管理各语言文字。
