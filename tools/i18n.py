r"""The texts of the other languages (crates/core/lang). The code writes every text in Chinese and English, through
tr("中文", "English"), te("English") or tf("English {hole}", ...); the English is the key of every other table.

  .venv\Scripts\python -I tools/i18n.py keys            lang/keys.tsv: every English text in the code, with its Chinese
  .venv\Scripts\python -I tools/i18n.py missing <code>  the texts lang/<code>.tsv lacks, one per line, as lang/<code>.todo
  .venv\Scripts\python -I tools/i18n.py merge <code>    lang/<code>.todo plus lang/<code>.done (one translation per line,
                                                        same order) into lang/<code>.tsv
  .venv\Scripts\python -I tools/i18n.py check           calls whose English can't be read from the code

A text made with format! keeps its holes: "{}" becomes "{0}", "{1}" and so on, "{n:.1}" becomes "{n}".
"""
import pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LANG = ROOT / "crates" / "core" / "lang"
# the programs a person sees; the service and the libraries only write logs and errors for the window to show
SOURCES = ["app", "agent", "run", "setup", "core", "win"]
CJK = re.compile(r"[\u3400-\u9fff\uff00-\uffef\u3000-\u303f]")


def tokens(src):
    """(kind, text, position): kind is 's' for a string literal (text decoded), 'i' for a name, 'p' for punctuation"""
    i, n = 0, len(src)
    out = []
    while i < n:
        c = src[i]
        if c.isspace():
            i += 1
        elif src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
        elif src.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if src.startswith("/*", i): depth, i = depth + 1, i + 2
                elif src.startswith("*/", i): depth, i = depth - 1, i + 2
                else: i += 1
        elif c == "r" and re.match(r'r#*"', src[i:]):
            m = re.match(r'r(#*)"', src[i:])
            end = '"' + m.group(1)
            j = src.find(end, i + len(m.group(0)))
            out.append(("s", src[i + len(m.group(0)):j], i))
            i = j + len(end)
        elif c == '"' or (c == "b" and src.startswith('b"', i)):
            if c == "b": i += 1
            j, buf = i + 1, []
            while src[j] != '"':
                if src[j] == "\\":
                    e = src[j + 1]
                    if e == "n": buf.append("\n"); j += 2
                    elif e == "t": buf.append("\t"); j += 2
                    elif e == "r": buf.append("\r"); j += 2
                    elif e == "0": buf.append("\0"); j += 2
                    elif e == "u":
                        k = src.index("}", j)
                        buf.append(chr(int(src[j + 3:k], 16))); j = k + 1
                    elif e == "\n":
                        j += 2
                        while src[j] in " \t\r\n": j += 1
                    elif e == "\r":
                        j += 3
                        while src[j] in " \t\r\n": j += 1
                    else: buf.append(e); j += 2
                else:
                    buf.append(src[j]); j += 1
            out.append(("s", "".join(buf), i))
            i = j + 1
        elif c == "'":
            m = re.match(r"'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'", src[i:])
            if m: i += len(m.group(0))
            else: i += 1  # a lifetime
        elif c.isalnum() or c == "_":
            m = re.match(r"[A-Za-z0-9_]+", src[i:])
            out.append(("i", m.group(0), i)); i += len(m.group(0))
        else:
            out.append(("p", c, i)); i += 1
    return out


def args(toks, k):
    """The arguments of the call whose '(' is toks[k]: lists of tokens, and the index after ')'"""
    depth, cur, res = 0, [], []
    j = k
    while j < len(toks):
        kind, t, _ = toks[j]
        if kind == "p" and t in "([{":
            depth += 1
            if depth > 1: cur.append(toks[j])
        elif kind == "p" and t in ")]}":
            depth -= 1
            if depth == 0:
                if cur: res.append(cur)
                return res, j + 1
            cur.append(toks[j])
        elif kind == "p" and t == "," and depth == 1:
            res.append(cur); cur = []
        else:
            cur.append(toks[j])
        j += 1
    return res, j


def template(fmt):
    """A format! string as a template: positional holes numbered, format specs dropped; None if it has {{ or }}"""
    if "{{" in fmt or "}}" in fmt: return None
    pos = [0]
    def hole(m):
        name = m.group(1).split(":")[0]
        if name == "":
            name = str(pos[0]); pos[0] += 1
        return "{" + name + "}"
    return re.sub(r"\{([^{}]*)\}", hole, fmt)


def text_of(arg):
    """The text of one argument: a literal, &format!("…", …), format!(…) or "…".into(); None when it is made at run time"""
    a = [t for t in arg if not (t[0] == "p" and t[1] == "&")]
    if not a: return None
    if a[0][0] == "s":
        rest = a[1:]
        if not rest or [t[1] for t in rest] in (["into", "(", ")"], ["to_string", "(", ")"]) or [t[1] for t in rest][:2] == [".", "into"] or [t[1] for t in rest][:2] == [".", "to_string"]:
            return a[0][1]
        return None
    if len(a) >= 4 and a[0][1] == "format" and a[1][1] == "!" and a[3][0] == "s":
        return template(a[3][1])
    return None


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "")


def unesc(s):
    out, i = [], 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s):
            out.append({"n": "\n", "t": "\t"}.get(s[i + 1], s[i + 1])); i += 2
        else:
            out.append(s[i]); i += 1
    return "".join(out)


def scan():
    """(keys in order of first appearance with their Chinese, problems)"""
    keys, zh, bad = [], {}, []
    for crate in SOURCES:
        for f in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            # the tables' own code
            if f.name == "i18n.rs": continue
            src = f.read_text(encoding="utf-8")
            # the tests hold made-up texts the program never shows
            cut = src.find("#[cfg(test)]")
            if cut >= 0: src = src[:cut]
            toks = tokens(src)
            # tables of ("中文", "English") pairs, shown through tr(z, e) elsewhere
            for k in range(len(toks) - 2):
                (k1, z, _), (_, comma, _), (k2, en, _) = toks[k], toks[k + 1], toks[k + 2]
                if k1 == k2 == "s" and comma == "," and CJK.search(z) and not CJK.search(en) and re.search(r"[A-Za-z]", en) \
                        and not re.search(r"[\\/%]|\.(exe|dll|lnk)$", en) and toks[k - 1][1] in "([,":
                    if en not in zh: keys.append(en); zh[en] = z
            for k, (kind, t, at) in enumerate(toks):
                if kind != "i" or t not in ("tr", "te", "tf", "te_in", "tf_in") or k + 1 >= len(toks) or toks[k + 1][1] != "(":
                    continue
                # a definition, not a call
                if k > 0 and toks[k - 1][1] == "fn": continue
                a, _ = args(toks, k + 1)
                line = src.count("\n", 0, at) + 1
                where = f"{f.relative_to(ROOT)}:{line}"
                if t == "tr":
                    if len(a) != 2: bad.append(f"{where}: tr with {len(a)} arguments"); continue
                    # a helper handing its own two arguments on: the texts are in its callers
                    if all(len(x) == 1 and x[0][0] == "i" for x in a): continue
                    en, z = text_of(a[1]), text_of(a[0])
                elif t in ("te_in", "tf_in"):
                    # the language comes first
                    if len(a) < 2 or all(len(x) == 1 and x[0][0] == "i" for x in a[:2]): continue
                    en, z = text_of(a[1]), None
                else:
                    if not a: continue
                    # a helper handing its own argument on
                    if len(a[0]) == 1 and a[0][0][0] == "i": continue
                    en, z = text_of(a[0]), None
                if en is None:
                    bad.append(f"{where}: {t}(…) English made at run time")
                    continue
                if not re.search(r"[A-Za-z]", en): continue
                if en not in zh:
                    keys.append(en); zh[en] = z or ""
                elif z and not zh[en]:
                    zh[en] = z
    return [(k, zh[k]) for k in keys], bad


def read_tsv(p):
    d = {}
    if p.exists():
        for line in p.read_text(encoding="utf-8").splitlines():
            if "\t" in line and not line.startswith("#"):
                k, v = line.split("\t", 1)
                d[unesc(k)] = unesc(v.split("\t")[0])
    return d


def holes(s):
    return sorted(re.findall(r"\{([A-Za-z0-9_]+)\}", s))


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "keys"
    if cmd in ("keys", "check"):
        keys, bad = scan()
        for b in bad: print(b)
        if cmd == "keys":
            LANG.mkdir(parents=True, exist_ok=True)
            (LANG / "keys.tsv").write_text("".join(f"{esc(k)}\t{esc(z)}\n" for k, z in keys), encoding="utf-8", newline="\n")
            print(f"{len(keys)} texts -> crates/core/lang/keys.tsv")
    elif cmd == "missing":
        code = sys.argv[2]
        have = read_tsv(LANG / f"{code}.tsv")
        keys = read_tsv(LANG / "keys.tsv")
        todo = [(k, z) for k, z in keys.items() if k not in have]
        (LANG / f"{code}.todo").write_text("".join(f"{esc(k)}\t{esc(z)}\n" for k, z in todo), encoding="utf-8", newline="\n")
        print(f"{len(todo)} missing -> crates/core/lang/{code}.todo")
    elif cmd == "merge":
        code = sys.argv[2]
        todo = [l.split("\t")[0] for l in (LANG / f"{code}.todo").read_text(encoding="utf-8").splitlines()]
        done = (LANG / f"{code}.done").read_text(encoding="utf-8").splitlines()
        if len(todo) != len(done):
            sys.exit(f"{code}: {len(todo)} texts but {len(done)} translations")
        have = read_tsv(LANG / f"{code}.tsv")
        bad = 0
        for k, v in zip(todo, done):
            k, v = unesc(k), unesc(v.strip("\ufeff"))
            if holes(k) != holes(v):
                print(f"holes differ: {k!r} -> {v!r}"); bad += 1; continue
            have[k] = v
        keys = read_tsv(LANG / "keys.tsv")
        order = [k for k in keys if k in have] + sorted(k for k in have if k not in keys)
        (LANG / f"{code}.tsv").write_text("".join(f"{esc(k)}\t{esc(have[k])}\n" for k in order if k in keys), encoding="utf-8", newline="\n")
        print(f"{code}: {len(todo) - bad} merged, {bad} refused")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
