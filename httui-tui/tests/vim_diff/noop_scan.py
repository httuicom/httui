"""List key sequences httui treats as a no-op while Neovim acts.

    python3 -I noop_scan.py WORK_DIR

A case counts as an httui no-op when its text, cursor and register are
exactly the start state; a key sequence is reported when that holds
for every mismatching case (i.e. the command looks unsupported).
"""

import collections
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from compare import fields, load  # noqa: E402


def main():
    work = sys.argv[1]
    cases = load(os.path.join(work, "cases.jsonl"))
    ht = load(os.path.join(work, "httui.jsonl"))
    nv = load(os.path.join(work, "nvim.jsonl"))
    stat = collections.OrderedDict()
    for cid, c in cases.items():
        a, b = ht[cid], nv[cid]
        if "panic" in a:
            continue
        d = fields(a, b)
        k = (c["group"], c["keys"])
        s = stat.setdefault(k, [0, 0])
        if not d:
            continue
        s[0] += 1
        noop = (a["lines"] == c["lines"] and (a["line"], a["col"]) == (c["line"], c["col"])
                and a["reg"] == "" and a["mode"] == "n")
        if noop:
            s[1] += 1
    for (g, k), (m, n) in stat.items():
        if m and n == m:
            print(f"{g:10} {k!r}  ({m} mismatches, all httui no-op)")


if __name__ == "__main__":
    main()
