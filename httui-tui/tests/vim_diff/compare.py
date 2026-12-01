"""Diff httui.jsonl against nvim.jsonl (both keyed by case id).

    python3 -I compare.py WORK_DIR            # summary per key sequence
    python3 -I compare.py WORK_DIR KEYS [N]   # first N mismatches for KEYS
    python3 -I compare.py WORK_DIR --user     # nvim --clean vs user config
"""

import collections
import json
import os
import sys


def load(path):
    out = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            if line.strip():
                rec = json.loads(line)
                out[rec["id"]] = rec
    return out


def fields(a, b):
    """Which observable fields differ between two results."""
    if "panic" in a:
        return ["panic"]
    diff = []
    if a["lines"] != b["lines"]:
        diff.append("text")
    if (a["line"], a["col"]) != (b["line"], b["col"]):
        diff.append("cursor")
    am, bm = a["mode"], b["mode"]
    if am != bm[:1] and not (am == "V" and bm == "V"):
        diff.append("mode")
    if a["reg"] != b["reg"] or (a["reg"] and a["regtype"] != b["regtype"]):
        diff.append("reg")
    return diff


def show(case, a, b):
    print(f"--- {case['id']} [{case['group']}/{case['buf']}] keys={case['keys']!r} "
          f"start=({case['line']},{case['col']})")
    print(f"    buffer: {case['lines']}")
    for tag, r in (("httui", a), ("nvim ", b)):
        if "panic" in r:
            print(f"    {tag}: PANIC {r['panic']}")
            continue
        print(f"    {tag}: cur=({r['line']},{r['col']}) mode={r['mode']} "
              f"reg={r['reg']!r}/{r['regtype']} lines={r['lines']}")


def main():
    work = sys.argv[1]
    cases = load(os.path.join(work, "cases.jsonl"))
    # VIM_DIFF_REF picks the reference run (e.g. nvim-vimcompat.jsonl).
    ref = os.environ.get("VIM_DIFF_REF", "nvim.jsonl")
    if len(sys.argv) > 2 and sys.argv[2] == "--user":
        left = load(os.path.join(work, "nvim-user.jsonl"))
        right = load(os.path.join(work, ref))
    else:
        left = load(os.path.join(work, "httui.jsonl"))
        right = load(os.path.join(work, ref))

    if len(sys.argv) > 2 and sys.argv[2] != "--user":
        want = sys.argv[2]
        limit = int(sys.argv[3]) if len(sys.argv) > 3 else 5
        shown = 0
        for cid, case in cases.items():
            if case["keys"] != want and not (want.startswith("@") and case["group"] == want[1:]):
                continue
            d = fields(left[cid], right[cid])
            if d:
                show(case, left[cid], right[cid])
                print(f"    diff: {d}")
                shown += 1
                if shown >= limit:
                    break
        return

    per_key = collections.OrderedDict()
    total = mism = 0
    by_field = collections.Counter()
    for cid, case in cases.items():
        total += 1
        d = fields(left[cid], right[cid])
        k = (case["group"], case["keys"])
        slot = per_key.setdefault(k, [0, 0, collections.Counter()])
        slot[0] += 1
        if d:
            mism += 1
            slot[1] += 1
            for f in d:
                slot[2][f] += 1
                by_field[f] += 1
    print(f"cases={total} mismatches={mism} by_field={dict(by_field)}")
    for (g, keys), (n, m, c) in per_key.items():
        if m:
            print(f"{g:12} {keys!r:28} {m:4}/{n:<4} {dict(c)}")


if __name__ == "__main__":
    main()
