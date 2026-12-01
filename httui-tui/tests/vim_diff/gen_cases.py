"""Generate vim differential-test cases as JSONL on stdout.

Each case: {"id", "group", "buf", "lines", "line", "col", "keys"}.
Every key sequence ends back in Normal mode (inserts close with <Esc>)
except the few that probe a mode on purpose.
"""

import json
import sys

BUFFERS = {
    "words": ["hello world foo", "  indented line here", "", "last line."],
    "punct": [
        "foo.bar(baz, qux);",
        "x = a+b*c; // end",
        'if (a[1] == "s t") { y(); }',
    ],
    "uni": ["héllo wörld ñandú", "日本語 テキスト です", "emoji 😀 here 🎉 end"],
    "space": ["trailing   ", "\ttabbed\tline", "   ", "a"],
    "single": ["a", "b", "c"],
    "empty": [""],
    "quotes": [
        "say \"hello there\" and 'bye now' ok",
        "call(f(a, b), [1, 2], {k: v})",
        '<a href="x">text</a> end',
    ],
    "para": ["para one a", "para one b", "", "para two a", "", "", "para three"],
    "nums": ["x 41 y", "count=7 and -3", "0x0f end"],
    "block": [
        "# t",
        "",
        "intro text here",
        "",
        "```http alias=r1",
        "GET https://api.example.com/users?page=1",
        "Authorization: Bearer tok",
        "X-Trace: abc def",
        "```",
        "",
        "tail prose",
    ],
}


def positions(lines):
    """Representative (line, col) starts: first/mid/last char, empty."""
    out = []
    seen = set()

    def add(l, c):
        if (l, c) not in seen:
            seen.add((l, c))
            out.append((l, c))

    for i, text in enumerate(lines, start=1):
        n = len(text)
        if n == 0:
            add(i, 0)
            continue
        add(i, 0)
        add(i, n // 2)
        add(i, n - 1)
    return out


def pick(lines, wanted):
    """Subset of positions: 'all', 'first', or a list of (l, c)."""
    if wanted == "all":
        return positions(lines)
    if wanted == "first":
        return [(1, 0)]
    if wanted == "few":
        ps = positions(lines)
        idx = sorted({0, len(ps) // 3, (2 * len(ps)) // 3, len(ps) - 1})
        return [ps[i] for i in idx]
    return wanted


PROSE = ["words", "punct", "uni", "space", "single", "empty", "quotes", "para"]

# Block body positions: request line, header line, last body line,
# fence header, closer, prose right after.
BLOCK_POS = [(6, 0), (6, 10), (6, 39), (7, 5), (8, 15), (5, 3), (9, 0), (3, 4)]

GROUPS = []


def group(name, keys, bufs=PROSE, where="all"):
    GROUPS.append((name, keys, bufs, where))


# --- motions -------------------------------------------------------------
group(
    "motion",
    [
        "h", "l", "j", "k", "w", "b", "e", "0", "^", "$", "gg", "G",
        "3l", "3h", "2w", "3b", "2e", "5j", "2k", "2G", "99l", "9j",
        "W", "B", "E", "ge", "gE", "_", "+", "-", "|", "3|", "g_", "<BS>",
        "<Space>", "%", "{", "}", "(", ")", "H", "M", "L", "gm",
        "fo", "Fo", "to", "To", "f ", "2fo", "fo;", "fo,", "to;", "tl;",
        "Fe,", "fz", "$j", "$jj", "$k", "jj", "j$k", "lj", "<End>j",
        "<Down>", "<Up>", "<Left>", "<Right>", "<Home>", "<End>",
    ],
)
group(
    "motion",
    ["w", "e", "b", "W", "E", "2w", "fa", "te", "$", "%", "ge"],
    bufs=["quotes", "punct", "uni"],
)

# --- operators -----------------------------------------------------------
group(
    "op",
    [
        "x", "3x", "X", "2X", "D", "dd", "2dd", "5dd", "dw", "3dw", "de",
        "db", "d0", "d^", "d$", "dj", "dk", "dG", "dgg", "dfo", "dto",
        "dFo", "dTo", "dl", "dh", "d2w", "2d2w", "dW", "dE", "dB", "dge",
        "d}", "d{", "d%", "dH", "dL", "d_", "d+", "d-", "fod;", "fod,",
        "yy", "yw", "y$", "ye", "yb", "yiw", "Y", "yj", "ygg", "yG",
        "cwXY<Esc>", "ceXY<Esc>", "cbXY<Esc>", "c$XY<Esc>", "CXY<Esc>",
        "ccXY<Esc>", "SXY<Esc>", "sXY<Esc>", "3sXY<Esc>", "cWXY<Esc>",
        "c0XY<Esc>", "cjXY<Esc>", "ctoXY<Esc>", "2cwXY<Esc>",
    ],
)
group(
    "op-ws",
    ["cw<Esc>", "cwZ<Esc>", "dw", "de", "yw", "cWZ<Esc>"],
    bufs=["words", "space", "punct"],
    where=[(1, 5), (1, 14), (2, 0), (2, 1), (1, 8), (3, 1), (1, 9), (2, 8)],
)

# --- text objects ----------------------------------------------------------
group(
    "textobj",
    [
        "diw", "daw", "ciwZ<Esc>", "caw<Esc>", "yiw", "yaw", "diW", "daW",
        'di"', 'da"', 'ci"Z<Esc>', "di'", "da'", "di(", "da(", "dib",
        "ci(Z<Esc>", "di[", "da[", "di{", "da{", "diB", "di<", "da<",
        "dit", "dat", "dis", "das", "dip", "dap", "yip", "2diw", "d2aw",
        "vi(d", "va\"d",
    ],
    bufs=["quotes", "punct", "words", "para", "uni"],
)

# --- paste / register ----------------------------------------------------
group(
    "paste",
    [
        "yyp", "yyP", "yy3p", "ddp", "ddP", "xp", "xP", "dwP", "yiwP",
        "yiwp", "yw$p", "Yjp", "yyjp", "yyGp", "ddGp", "2yyGp", "yyggP",
        "dd3p", "yw2P", "dwwP", "y$P", "yl3p", "Dp", "dejp", "yyGP",
        "\"ayy\"ap", "\"_ddp", "yy\"0p", "dd\"1p", "xu\"-p",
        # yank then delete then paste: vim pastes the delete
        "yiwjddp", "yiwddP", "ywxp", "yyjxp", "yiwdwP",
    ],
)
group(
    "quote-scan",
    ['di"', 'da"', "ci\"Z<Esc>", "da'", "da(", "daw"],
    bufs=[['"a" x "b"', "f( x ) ( y )", "k 'q' z"]],
    where=[(1, 4), (1, 0), (2, 7), (2, 3), (3, 0), (3, 6)],
)

# --- single-key edits ----------------------------------------------------
group(
    "edit",
    [
        "J", "3J", "gJ", "rX", "3rX", "r<CR>", "~", "3~", "g~w", "gUw",
        "guw", "gUU", "guu", "g~~", ">>", "<lt><lt>", "2>>", ">j", "<lt>j",
        "<C-a>", "<C-x>", "5<C-a>", "Rxy<Esc>", "Rxyz<BS><Esc>", "xx",
        "ddu", "J.", "~~~",
    ],
)
group("edit-nums", ["<C-a>", "<C-x>", "5<C-a>", "w<C-a>", "3<C-x>"], bufs=["nums"])

# --- insert entries ------------------------------------------------------
group(
    "insert",
    [
        "iZ<Esc>", "aZ<Esc>", "IZ<Esc>", "AZ<Esc>", "oZ<Esc>", "OZ<Esc>",
        "gIZ<Esc>", "3iZ<Esc>", "2aZ<Esc>", "3oZ<Esc>", "2OZ<Esc>",
        "3AZ<Esc>", "i<Esc>", "a<Esc>", "A<Esc>", "o<Esc>", "O<Esc>",
        "iab<CR>cd<Esc>", "A<CR>Z<Esc>", "i<BS><Esc>", "a<BS><Esc>",
        "i<Del><Esc>", "A<BS><BS>Z<Esc>", "iab<Left>Z<Esc>",
        "iab<Right>Z<Esc>", "i<Up>Z<Esc>", "i<Down>Z<Esc>", "A<Home>Z<Esc>",
        "i<End>Z<Esc>", "iab<C-w>Z<Esc>", "A<C-w>Z<Esc>", "A<C-u>Z<Esc>",
        "iab<C-h>Z<Esc>", "i<C-o>xZ<Esc>", "gi<Esc>", "AZ<Esc>gi!<Esc>",
        "i(<Esc>", "i\"<Esc>",
    ],
)
group(
    "insert-indent",
    ["oZ<Esc>", "OZ<Esc>", "A<CR>Z<Esc>", "ccZ<Esc>", "SZ<Esc>"],
    bufs=["words", "space"],
    where=[(2, 5), (2, 19), (2, 0), (2, 1), (3, 1)],
)

# --- dot repeat ----------------------------------------------------------
group(
    "dot",
    [
        "x.", "x..", "3x.", "x2.", "dw.", "dd.", "2dd.", "de.", "D.",
        "ciwZ<Esc>w.", "cwZ<Esc>w.", "AZ<Esc>j.", "IZ<Esc>j.", "oZ<Esc>.",
        "OZ<Esc>.", "iZ<Esc>.", "aZ<Esc>l.", "3iZ<Esc>.", "sZ<Esc>l.",
        "SZ<Esc>j.", "J.", "~.", "rX.", "p.", "yyp.", "ddp.", "dfo.",
        "dto;.", "dawu.", "xu.", "x<C-r>.", "iab<BS>c<Esc>.", "ccZ<Esc>j.",
        "C<Esc>j.", "vld.", "Vd.", "viwd.", ">>.", "di(.",
    ],
)

# --- undo / redo ---------------------------------------------------------
group(
    "undo",
    [
        "xu", "xxu", "xxuu", "xu<C-r>", "xxuu<C-r>", "dwu", "ddu", "ddjddu",
        "ddjdduu", "3xu", "ciwZ<Esc>u", "AZ<Esc>u", "oZ<Esc>u", "OZ<Esc>u",
        "iab<CR>cd<Esc>u", "Ju", "pu", "yypu", "ddpu", "xu<C-r><C-r>",
        "uu", "<C-r>", "x$u", "jxggu", "dGu", "dggu", "D<C-r>u", "iZ<Esc>ux",
        "x.u", "x.uu", "vjdu", "Vjdu", "viwdu", "~u", "rXu", "Rab<Esc>u",
        "U", "xU",
    ],
)

# --- visual --------------------------------------------------------------
group(
    "visual",
    [
        "vd", "vlld", "vwd", "ved", "v$d", "vjd", "vkd", "v0d", "vbd",
        "Vd", "Vjd", "Vkd", "VGd", "Vggd", "vlly", "vllyP", "vjyP", "Vyp",
        "VjyP", "viwd", "vawd", "vi\"d", "va(d", "vllc", "vllcZ<Esc>",
        "VcZ<Esc>", "vll~", "vllU", "vllu", "Vj>", "Vj<lt>", "vllohd",
        "vjJ", "vjx", "VjD", "vllX", "vllp", "yiwwviwp", "yywVp",
        "v<Esc>", "vl<Esc>gvd", "vlvd", "vVd", "Vvd", "v3ld", "v2wd",
        "vfod", "vtod", "vGd", "vggd", "v%d", "v}d", "vip<Esc>", "vipd",
        "<C-v>jd", "vjr-", "vllS",
    ],
)

# --- search --------------------------------------------------------------
group(
    "search",
    [
        "/o<CR>", "/o<CR>n", "/o<CR>nn", "/o<CR>N", "?o<CR>", "?o<CR>n",
        "?o<CR>N", "/line<CR>", "/zzz<CR>", "*", "#", "*n", "#n", "*N",
        "d/o<CR>", "c/o<CR>Z<Esc>", "y/o<CR>P", "/o<CR>x.n.", "/e<CR>d n",
        "/l<CR>cwZ<Esc>n.", "/o/e<CR>", "/[a-z]d<CR>", "/o<CR>ggn",
        "G?o<CR>", "/o<CR>dgn", "gn<Esc>", "/<CR>",
    ],
    bufs=["words", "punct", "quotes", "uni", "para"],
)
group(
    "search-case",
    ["/hello<CR>", "/Hello<CR>", "*", "/HELLO<CR>"],
    bufs=[["Hello there", "and hello again", "HELLO end"]],
    where="first",
)

# --- ex commands ---------------------------------------------------------
group(
    "ex",
    [
        ":s/o/0/<CR>", ":s/o/0/g<CR>", ":%s/o/0/<CR>", ":%s/o/0/g<CR>",
        ":%s/o/0/gu<CR>", ":%s/o/0/g<CR>u", ":%s/l/L/<CR>u<C-r>",
        ":2<CR>", ":$<CR>", ":2d<CR>", ":d<CR>", ":%d<CR>", ":1,2d<CR>",
        ":m+1<CR>", ":t.<CR>", ":2,3j<CR>", ":%s/zzz/y/<CR>",
        ":%s/\\(o\\)/[\\1]/g<CR>", ":%s/o\\+/0/g<CR>", ":%s/^/> /<CR>",
        ":%s/$/;/<CR>", ":%s/./X/<CR>", ":normal! x<CR>", ":%norm A;<CR>",
        ":3<CR>dd", ":g/o/d<CR>", ":v/o/d<CR>", ":%s#o#0#g<CR>",
        ":undo<CR>", ":%s/o/0/g<CR>:undo<CR>",
    ],
    bufs=["words", "punct", "para", "uni"],
    where=[(1, 0), (2, 3)],
)

# --- marks / macros / misc missing ---------------------------------------
group(
    "misc",
    [
        "majd'a", "majd`a", "mak'a", "jma``", "qaxq@a", "qaxjq2@a",
        "qaAZ<Esc>jq@a@@", "x:<Esc>", "&", "g&", "gp", "gP",
        "yy]p", "gv", "g;", "g,", "gi", "gJ", "gq",
        "=j", "==",
    ],
    bufs=["words", "para"],
    where="few",
)

# --- block bodies ----------------------------------------------------------
BLOCK_KEYS = [
    "h", "l", "j", "k", "w", "b", "e", "0", "^", "$", "W", "B", "fa", "ta",
    "f/;", "F/", "jj", "kk", "$j", "$k", "gg", "G", "3j", "2k", "{", "}",
    "x", "3x", "X", "D", "dd", "2dd", "dw", "de", "db", "d$", "d0", "dj",
    "dk", "dG", "dgg", "df/", "dt/", "yyp", "yyP", "ddp", "ddP", "xp",
    "yiwP", "yw$p", "yyjp", "Yjp", "cwZ<Esc>", "ceZ<Esc>", "ccZ<Esc>",
    "CZ<Esc>", "sZ<Esc>", "SZ<Esc>", "ciwZ<Esc>", "diw", "daw", "ci\"Z<Esc>",
    "iZ<Esc>", "aZ<Esc>", "IZ<Esc>", "AZ<Esc>", "oZ<Esc>", "OZ<Esc>",
    "A<CR>Z<Esc>", "i<BS><Esc>", "x.", "dw.", "dd.", "AZ<Esc>j.", "xu",
    "ddu", "xu<C-r>", "ciwZ<Esc>u", "oZ<Esc>u", "vlld", "vjd", "Vd", "Vjd",
    "vjy", "Vyp", "viwd", "vllcZ<Esc>", "J", "~", "/a<CR>", "/a<CR>n",
    "?a<CR>", "*", "%", "e%",
]
group("block", BLOCK_KEYS, bufs=["block"], where=BLOCK_POS)
group(
    "seam",
    ["dd", "yyp", "yyP", "J", "dj", "dk", "j", "k", "w", "b", "e", "x", "oZ<Esc>",
     "OZ<Esc>", "ddp", "Vjd", "vjd", "vjy", "dG", "dgg", "AZ<Esc>", "yyjp"],
    bufs=[["intro", "```http", "GET https://x.io", "```", "tail"]],
    where=[(1, 0), (1, 4), (3, 0), (4, 0), (5, 0), (5, 3)],
)
group(
    "block-goto",
    ["3G", "6G", "7G", "9G", "10G", "11G", ":6<CR>", ":10<CR>", "6Gx", "10Gx",
     ":%s/a/A/g<CR>", ":%s/a/A/g<CR>u", ":%s/tok/TOK/<CR>"],
    bufs=["block"],
    where=[(1, 0), (6, 4)],
)


def main():
    out = sys.stdout
    n = 0
    for name, keys_list, bufs, where in GROUPS:
        for b in bufs:
            if isinstance(b, list):
                lines, bname = b, "custom"
            else:
                lines, bname = BUFFERS[b], b
            for (l, c) in pick(lines, where):
                if l > len(lines):
                    continue
                c = min(c, max(len(lines[l - 1]) - 1, 0))
                for keys in keys_list:
                    n += 1
                    rec = {
                        "id": f"{n:05d}",
                        "group": name,
                        "buf": bname,
                        "lines": lines,
                        "line": l,
                        "col": c,
                        "keys": keys,
                    }
                    out.write(json.dumps(rec, ensure_ascii=False) + "\n")
    print(n, file=sys.stderr)


if __name__ == "__main__":
    main()
