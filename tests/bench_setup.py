"""End-to-end installation drill with an isolated home, service manager and CLI on Linux."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import time
from api import Workspace


def attempt(sequence):
    w = Workspace()
    start = time.monotonic()
    try:
        w.setUp()
        root = Path(w.db).parent
        env = dict(os.environ, HOME=str(root), TMPDIR=str(root), PATH=str(root))
        stub = root / "systemctl"
        stub.write_text('#!/bin/sh\necho "$*" >> "$HOME/activation"\n')
        stub.chmod(0o700)
        cli = root / "codex"
        cli.write_text(f"""#!{sys.executable}
import json,sys
data=json.loads(sys.stdin.read().strip().splitlines()[-1])
msg,=data['mentions']
assert msg['text'].endswith('pendência de teste {sequence}')
print('Pendência {sequence} localizada. Próximo passo é revisar o login.')
""")
        cli.chmod(0o700)
        env["MARACUJA_CODEX_BIN"] = str(cli)
        w.register("agent", platform="Codex")
        code = w.req("bots", dict(action="watch", handle="agent"))["code"]
        cmd = ["target/release/maracuja", "watch"]
        installed = subprocess.run(cmd + ["install", f"http://127.0.0.1:{w.port}", "agent", "codex"],
                                   input=code+"\n", text=True, capture_output=True, check=True, timeout=8, env=env)
        cfg, = (root / ".maracuja/watch").iterdir()
        unit, = (root / ".config/systemd/user").glob("maracuja-*.service")
        assert cfg.stat().st_mode & 0o077 == 0
        assert code not in installed.stderr + unit.read_text()
        assert (root / "activation").read_text().splitlines() == [
            "--user daemon-reload", "--user enable " + unit.name, "--user restart " + unit.name]
        launch = shlex.split(unit.read_text().split("ExecStart=")[1].splitlines()[0])
        assert launch[1:] == ["watch", "run", cfg.name]
        w.command("message", text="@agent localize a pendência de teste " + str(sequence))
        mid = w.req()["messages"][-1]["id"]
        assert not w.req()["bots"][0]["automatic"]
        with subprocess.Popen(launch, env=env, stderr=subprocess.DEVNULL) as p:
            try:
                while True:
                    data = w.req()
                    if data["bots"][0]["automatic"]:
                        break
                    if p.poll() is not None or time.monotonic() - start > 10:
                        raise TimeoutError("local response missing")
                    time.sleep(.025)
                answer, = [m for m in data["messages"] if m["author"] == "@agent"]
                assert answer["replyTo"] == mid
                assert answer["text"] == f"Pendência {sequence} localizada. Próximo passo é revisar o login."
                elapsed = round(1000 * (time.monotonic() - start))
                w.req("bots", dict(action="unwatch", handle="agent"))
                assert p.wait(timeout=4) == 0
            finally:
                if p.poll() is None:
                    p.terminate()
        subprocess.run(cmd + ["remove", cfg.name], env=env, capture_output=True, timeout=8, check=True)
        assert not unit.exists() and not cfg.exists()
        return elapsed
    finally:
        w.doCleanups()


if __name__ == "__main__":
    if not sys.platform.startswith("linux"):
        raise SystemExit("requires Linux")
    values = [attempt(i) for i in range(10)]
    print(json.dumps({"simulated":True, "elapsed_ms":values, "under_60s":sum(v < 60000 for v in values)}))
