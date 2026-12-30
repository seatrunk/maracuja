"""Measure enqueue -> claim -> process -> linked answer on a disposable workspace."""
import argparse
import json
import math
import os
from pathlib import Path
import sqlite3
import time
from api import Workspace


def measure(binary, sequences):
    w = Workspace()
    try:
        w.setUp()
        w.stop(w.app)
        root = Path(w.db).parent
        exe = root / "fake"
        exe.write_text("""#!/usr/bin/env python3
from pathlib import Path
import sys,time
with Path(__file__).with_suffix('.times').open('a') as log:
    print(time.time_ns() // 1_000_000, file=log)
print("Ok")
""")
        exe.chmod(0o700)
        w.env["MARACUJA_CODEX_BIN"] = str(exe)
        w.start(binary)
        handles = ["sample-" + str(i) for i in range(math.ceil(sequences / 50))]
        db = sqlite3.connect(w.db)
        w.addCleanup(db.close)
        for h in handles:
            w.register(h, platform="Codex")
            w.req("bots/profile", dict(handle=h, hourlyLimit=200))
            db.execute("INSERT INTO bot_cli_runtimes(handle,driver,signed_in) VALUES(?,'codex',1)", (h,))
            db.commit()
        timings = []
        last_id = 0
        for seq in range(sequences):
            h = handles[seq // 50]
            for i in range(3):
                w.command("message", text=f"@{h} teste {seq}-{i}")
                end = time.monotonic() + 14
                while True:
                    row = db.execute("""SELECT m.id,m.created,n.attempt,r.created FROM bot_notices n
                        JOIN messages m ON m.id=n.message JOIN bot_replies b ON b.parent=m.id
                        JOIN messages r ON r.id=b.message WHERE n.message>? AND n.handle=?""",(last_id,h)).fetchone()
                    if row:
                        break
                    if time.monotonic() >= end:
                        raise TimeoutError("missing reply")
                    time.sleep(.005)
                last_id, queued, claimed, answered = row
                started = int(exe.with_suffix(".times").read_text().splitlines()[-1])
                timings.append((claimed-queued,started-queued,answered-queued))
        total = sequences * 3
        assert db.execute("SELECT COUNT(*),COUNT(DISTINCT parent) FROM bot_replies").fetchone() == (total,total)
        assert not db.execute("SELECT 1 FROM bot_inbox WHERE pending=1").fetchone()
        assert len(exe.with_suffix(".times").read_text().splitlines()) == total
        print(json.dumps({"sequences":sequences, "turns":total, "first_three_ms":timings[:3],
                          "p95_ms":dict(zip(["claim","process","reply"],
                             [sorted(col)[math.ceil(total*.95)-1] for col in zip(*timings)]))}))
    finally:
        w.doCleanups()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default="target/release/maracuja")
    parser.add_argument("--sequences", type=int, default=100)
    args = parser.parse_args()
    measure(args.binary,args.sequences)
