r"""Builds the program for other computers and packs it twice. target/PrismGuard-<version>-windows-x64.zip is a portable program:
unpacked, it is a PrismGuard folder; double-clicking PrismGuard.exe is all there is to it. What needs an administrator (always
protected programs, the Flare service) is done from buttons in the window, through UAC. target/PrismGuardSetup-<version>.exe
installs the same files for the person alone (crates/setup): Start menu entry, Windows' installed apps, an uninstaller.

  .venv\Scripts\python -I tools/release.py   (a venv made by uv; the script needs nothing outside the standard library)

Unlike a plain "cargo build --release" the exe needs no Visual C++ runtime and holds no paths of this computer. The licences of
everything inside it are collected from the sources cargo has downloaded.
"""
import collections, hashlib, json, os, pathlib, re, subprocess, sys, tomllib, zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "target"
TRIPLE = "x86_64-pc-windows-msvc"
HOME = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")

def run(*a, **k): return subprocess.run(a, cwd=ROOT, check=True, **k)
def ask(*a): return run(*a, stdout=subprocess.PIPE).stdout.decode()

def flags_env():
    sysroot = ask("rustc", "--print", "sysroot").strip()
    # /DEPENDENTLOADFLAG:0x800: the DLLs a program needs to start come from System32 only, never from its own folder
    # (a version.dll put beside PrismGuardSetup.exe in 下载 would otherwise run inside it)
    flags = ["-C", "target-feature=+crt-static", "-C", "link-arg=/DEPENDENTLOADFLAG:0x800"] + [f"--remap-path-prefix={a}={b}" for a, b in [(HOME, "cargo"), (sysroot, "rust"), (ROOT, "prismguard")]]
    return dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))

def build():
    run("cargo", "build", "--release", "--locked", "--workspace", "--target", TRIPLE, "--target-dir", str(OUT / "dist"), env=flags_env())
    return [OUT / "dist" / TRIPLE / "release" / n for n in ("PrismGuard.exe", "PrismGuardAgent.exe", "PrismGuardRun.exe", "PrismGuardService.exe", "PrismGuardMask.dll")]

def build_setup(files):
    """The installer, carrying `files` (name -> bytes), which build.rs packs into it from PG_PAYLOAD_DIR"""
    stage = OUT / "dist" / "payload"
    if stage.exists():
        for f in stage.iterdir(): f.unlink()
    stage.mkdir(parents=True, exist_ok=True)
    for name, data in files.items(): (stage / name).write_bytes(data)
    run("cargo", "build", "--release", "--locked", "-p", "prismguard-setup", "--target", TRIPLE, "--target-dir", str(OUT / "dist"), env=dict(flags_env(), PG_PAYLOAD_DIR=str(stage)))
    return OUT / "dist" / TRIPLE / "release" / "PrismGuardSetup.exe"

# programs with a window of their own (or none at all): built as console programs they would open a terminal window
WINDOWED = {"PrismGuard.exe", "PrismGuardAgent.exe", "PrismGuardRun.exe", "PrismGuardSetup.exe"}

def dependent_load_flags(d):
    """IMAGE_LOAD_CONFIG_DIRECTORY64.DependentLoadFlags of a PE file's bytes (/DEPENDENTLOADFLAG), None without one"""
    pe = int.from_bytes(d[0x3C:0x40], "little")
    nsec, optsz = int.from_bytes(d[pe + 6:pe + 8], "little"), int.from_bytes(d[pe + 20:pe + 22], "little")
    opt = pe + 24
    rva, size = int.from_bytes(d[opt + 112 + 80:opt + 112 + 84], "little"), int.from_bytes(d[opt + 112 + 84:opt + 112 + 88], "little")
    if not rva or size < 0x50: return None
    for i in range(nsec):
        s = opt + optsz + 40 * i
        vs, va, rs, raw = (int.from_bytes(d[s + 8 + 4 * k:s + 12 + 4 * k], "little") for k in range(4))
        if va <= rva < va + max(vs, rs): return int.from_bytes(d[rva - va + raw + 0x4E:rva - va + raw + 0x50], "little")

def check(exe):
    d = exe.read_bytes()
    if dependent_load_flags(d) != 0x800: sys.exit(f"{exe.name} would take DLLs it needs from its own folder (DependentLoadFlags {dependent_load_flags(d)})")
    if exe.name in WINDOWED:
        pe = int.from_bytes(d[0x3C:0x40], "little")
        subsystem = int.from_bytes(d[pe + 24 + 68:pe + 24 + 70], "little")
        if subsystem != 2: sys.exit(f"{exe.name} would open a terminal window (subsystem {subsystem}, not 2)")
    for w in {str(pathlib.Path.home()), pathlib.Path.home().name + "\\", str(ROOT), "VCRUNTIME140"}:
        for v in (w.encode(), w.replace("\\", "/").encode(), w.encode("utf-16-le")):
            m = re.search(rb"[ -~]{0,80}" + re.escape(v) + rb"[ -~]{0,80}", d)
            if m: sys.exit(f"{w!r} is in the exe: {m[0]!r}")

README = """PrismGuard

双击 PrismGuard.exe 就能用，不用安装。它在右下角托盘里运行，关掉窗口也照样记录；
在托盘菜单里点“退出 PrismGuard”才会退出。不用了：先在“设置”里点“全部移除”，再删掉这个文件夹。

Double-click PrismGuard.exe; nothing to install. It runs in the tray at the bottom right and keeps recording
after you close the window; "Quit PrismGuard" in the tray menu quits it. To stop using it: click "Remove all"
in Settings, then delete this folder.

Windows 11. PolyForm Noncommercial 1.0.0 (LICENSE.txt).
"""

# README.txt of an installed copy (PrismGuardSetup)
README_INSTALLED = """PrismGuard

从开始菜单或桌面快捷方式打开。它在右下角托盘里运行，关掉窗口也照样记录；
在托盘菜单里点“退出 PrismGuard”才会退出。不用了：在 Windows 设置的“应用”里卸载 PrismGuard。

Open it from the Start menu or the desktop shortcut. It runs in the tray at the bottom right and keeps recording
after you close the window; "Quit PrismGuard" in the tray menu quits it. To remove it, uninstall PrismGuard under
Apps in Windows Settings.

Windows 11. PolyForm Noncommercial 1.0.0 (LICENSE.txt).
"""

# Packages that compile in C code of others, whose licence sits in a subfolder
BUNDLED = {"minhook": ["minhook/LICENSE.txt"]}

def licences():
    """What's compiled in, without what only helps to build it."""
    used = {tuple(l.split(" ")[:2]) for l in ask("cargo", "tree", "--locked", "-e", "normal", "--target", TRIPLE, "--prefix", "none").splitlines() if l}
    texts, lines, bare = collections.defaultdict(list), [], []
    for p in sorted(json.loads(ask("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TRIPLE))["packages"], key=lambda p: p["name"]):
        if p["source"] is None or (p["name"], "v" + p["version"]) not in used: continue
        name = f"{p['name']} {p['version']}"
        lines.append(f"{name}  -  {p['license'] or 'see its text below'}  -  {p['repository'] or 'https://crates.io/crates/' + p['name']}")
        top = pathlib.Path(p["manifest_path"]).parent
        files = [f for f in sorted(top.iterdir()) if f.is_file() and re.match(r"(?i)(licen[sc]e|copying|notice|copyright|unlicense)", f.name) and f.suffix.lower() not in (".rs", ".py", ".toml")]
        for rel in BUNDLED.get(p["name"], []):
            if not (top / rel).is_file(): sys.exit(f"{name}: {rel} is missing")
            files.append(top / rel)
        if not files: bare.append(f"{name}  -  {', '.join(p['authors']) or 'authors: see its page'}")
        for f in files: texts["\n".join(l.rstrip() for l in f.read_text("utf-8-sig", "replace").strip().splitlines())].append(f"{name} ({f.relative_to(top).as_posix()})")
    bar = "=" * 100
    parts = ["PrismGuard contains the following works of others. Each stays under its own licence; PrismGuard's licence doesn't change that.",
        "The sources of all of them are at the addresses given here.",
        "Also inside: the Rust standard library (MIT or Apache-2.0, https://github.com/rust-lang/rust).", bar, "\n".join(lines), bar,
        "These packages come without a licence file of their own; the texts of the licences named above are further down:\n\n" + "\n".join(bare)]
    for t, who in sorted(texts.items(), key=lambda x: (-len(x[1]), x[1][0].lower())): parts += [bar, ", ".join(who), t]
    return "\n\n".join(parts) + "\n", len(lines), bare

def main():
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    exes = build()
    for exe in exes: check(exe)
    text, n, bare = licences()
    out = OUT / f"PrismGuard-{version}-windows-x64.zip"
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for exe in exes: z.write(exe, "PrismGuard/" + exe.name)
        z.writestr("PrismGuard/README.txt", README.replace("\n", "\r\n"))
        z.writestr("PrismGuard/LICENSE.txt", (ROOT / "LICENSE").read_text("utf-8").replace("\n", "\r\n"))
        z.writestr("PrismGuard/THIRD-PARTY-LICENSES.txt", text.replace("\n", "\r\n"))
    print(f"{n} packages, {len(bare)} without a licence file")
    print(f"{out}\n{out.stat().st_size} bytes, SHA-256 {hashlib.sha256(out.read_bytes()).hexdigest()}")
    files = {exe.name: exe.read_bytes() for exe in exes}
    files["README.txt"] = README_INSTALLED.replace("\n", "\r\n").encode("utf-8")
    files["LICENSE.txt"] = (ROOT / "LICENSE").read_text("utf-8").replace("\n", "\r\n").encode("utf-8")
    files["THIRD-PARTY-LICENSES.txt"] = text.replace("\n", "\r\n").encode("utf-8")
    setup = build_setup(files)
    check(setup)
    out = OUT / f"PrismGuardSetup-{version}.exe"
    out.write_bytes(setup.read_bytes())
    print(f"{out}\n{out.stat().st_size} bytes, SHA-256 {hashlib.sha256(out.read_bytes()).hexdigest()}")

main()
