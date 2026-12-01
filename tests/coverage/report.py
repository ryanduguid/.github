"""Write Codecov LCOV from kcov's shell coverage of the commit-msg hook.

Usage: report.py <hook> <coverage dir>

Writes <coverage dir>/commit-msg.lcov and exits 1 unless every measured line
of <hook> ran.
"""

import json
import os
import sys


def main(hook, out):
    del hook
    with open(os.path.join(out, "kcov", "commit-msg", "codecov.json"), encoding="utf-8") as handle:
        (shell,) = json.load(handle)["coverage"].values()
    hits = {int(number): int(count) for number, count in shell.items()}
    missed = sorted(number for number, count in hits.items() if count == 0)
    with open(os.path.join(out, "commit-msg.lcov"), "w", encoding="utf-8") as handle:
        handle.write("SF:.githooks/commit-msg\n")
        for number in sorted(hits):
            handle.write("DA:%d,%d\n" % (number, hits[number]))
        handle.write("LF:%d\nLH:%d\nend_of_record\n" % (len(hits), len(hits) - len(missed)))

    print("commit-msg: %d of %d lines ran (%.2f%%)"
          % (len(hits) - len(missed), len(hits), 100 * (len(hits) - len(missed)) / len(hits)))
    if missed:
        print("commit-msg: lines never run: " + ", ".join(map(str, missed)))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
