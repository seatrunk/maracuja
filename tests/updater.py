"""Run from the repository root after cargo build --release --locked."""
import http.client
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("updater", "deploy/auto_update.py")
u = importlib.util.module_from_spec(spec)
spec.loader.exec_module(u)
VERSION = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
NEW = Path("target/release/maracuja")
OLD = Path(os.environ.get("PREVIOUS_BINARY", NEW))
HOST = "maracuja.test"


class PublicRepository(unittest.TestCase):
    def test_anonymous_https_only(self):
        self.assertEqual(u.REPO, "https://github.com/seatrunk/maracuja.git")
        with patch.object(u.subprocess, "check_output", return_value=b"a"*64 + b"\trefs/heads/main\n") as run:
            self.assertEqual(u.head(), "a"*64)
        cmd, = run.call_args.args
        env = run.call_args.kwargs["env"]
        self.assertEqual(cmd[-4:], ["ls-remote", "--exit-code", u.REPO, u.MAIN])
        for setting in ("credential.helper=", "http.followRedirects=false", "http.sslVerify=true"):
            self.assertIn(setting, cmd)
        self.assertEqual(env["GIT_ALLOW_PROTOCOL"], "https")
        self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
        self.assertEqual(env["GIT_CONFIG_NOSYSTEM"], "1")
        self.assertEqual(env["GIT_CONFIG_GLOBAL"], "/dev/null")
        self.assertEqual(env["HOME"], "/dev/null")
        self.assertNotIn("GIT_SSH_COMMAND", env)
        self.assertNotIn("SSH_AUTH_SOCK", env)

    def test_install_has_no_keys_or_prompt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with (patch.multiple(u, ETC=root, STATE=root/"state", UNITS=root, BIN=root/"app"),
                  patch.object(u, "current"), patch.object(u, "probe") as probe,
                  patch.object(u.sys.stdin, "isatty", return_value=True),
                  patch.object(u.os, "uname") as platform, patch.object(u.shutil, "which", return_value=True) as which,
                  patch.object(u.subprocess, "run") as run, patch("builtins.input", side_effect=AssertionError)):
                platform.return_value.machine = "x86_64"
                u.install()
                probe.assert_called_once()
                self.assertEqual((root/"auto_update.py").read_bytes(), Path(u.__file__).read_bytes())
                self.assertEqual((root/"maracuja-update.service").read_bytes(), u.SERVICE)
                self.assertEqual((root/"maracuja-update.timer").read_bytes(), u.TIMER)
                self.assertFalse(any((root/"state").iterdir()))
                self.assertFalse(any(root.glob("update_*")))
                self.assertTrue(all(c.args[0][0] == "systemctl" for c in run.call_args_list))
                self.assertFalse(any(c.args[0].startswith("ssh") for c in which.call_args_list))

    def test_cannot_read_stops_install(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            existing = root/"auto_update.py"
            existing.write_bytes(b"previous")
            with (patch.multiple(u, ETC=root, STATE=root/"state", UNITS=root, BIN=root/"app"),
                  patch.object(u, "current"), patch.object(u, "probe", side_effect=RuntimeError("no fetch")),
                  patch.object(u.sys.stdin, "isatty", return_value=True),
                  patch.object(u.os, "uname") as platform, patch.object(u.shutil, "which", return_value=True),
                  patch.object(u.subprocess, "run") as run):
                platform.return_value.machine = "x86_64"
                with self.assertRaisesRegex(RuntimeError, "no fetch"):
                    u.install()
                self.assertEqual(existing.read_bytes(), b"previous")
                run.assert_not_called()


class Updater(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.repo = root / "remote"
        paths = patch.multiple(u, ETC=root / "etc", STATE=root / "state",
                               DATA=root / "data", BIN=root / "bin", PORT=0,
                               REPO=self.repo.as_uri(), GIT_PROTOCOL="file", service=self.service)
        paths.start()
        self.addCleanup(paths.stop)
        u.ETC.mkdir()
        u.STATE.mkdir()
        (root / "private").mkdir()
        u.DATA.symlink_to(root / "private", target_is_directory=True)
        self.config = ("MARACUJA_PUBLIC_ORIGIN=https://" + HOST + "\n").encode()
        (u.ETC / "server.env").write_bytes(self.config)
        shutil.copy2(OLD, u.BIN)
        self.actions = []
        self.app = None
        self.addCleanup(self.stop)
        self.service("start")
        c = http.client.HTTPConnection("127.0.0.1", u.PORT, timeout=5)
        c.request("POST", "/api/session", json.dumps(dict(name="admin",
                  password="test-password-123", invite="a"*64)),
                  {"Host": HOST, "Origin": "https://" + HOST, "X-Forwarded-Proto": "https",
                   "Content-Type": "application/json"})
        r = c.getresponse()
        self.assertEqual(r.status, 200, r.read())
        self.cookie = r.getheader("Set-Cookie").split(";")[0]
        c.close()
        self.actions.clear()

    def stop(self):
        if self.app:
            self.app.terminate()
            self.app.wait(timeout=5)
            self.app.stdout.close()
            self.app = None

    def service(self, action):
        self.actions.append(action)
        if action == "is-active":
            self.assertIsNone(self.app.poll())
        if action in ("stop", "restart"):
            self.stop()
        if action in ("start", "restart"):
            self.app = subprocess.Popen([u.BIN], stdout=subprocess.PIPE, text=True,
                env=dict(PORT="0", MARACUJA_EMPTY="1", MARACUJA_DATA=str(u.DATA),
                         MARACUJA_SETUP_CODE="a"*64, MARACUJA_PUBLIC_ORIGIN="https://" + HOST))
            u.PORT = int(self.app.stdout.readline().strip().split(":")[-1])

    def assert_session(self):
        c = http.client.HTTPConnection("127.0.0.1", u.PORT, timeout=5)
        c.request("GET", "/api/session", headers={"Host": HOST, "X-Forwarded-Proto": "https",
                                                "Cookie": self.cookie})
        self.assertEqual(json.loads(c.getresponse().read())["name"], "admin")
        c.close()
        self.assertEqual((u.ETC / "server.env").read_bytes(), self.config)

    def test_activate(self):
        u.activate(u.current(), "a"*40, VERSION, NEW.read_bytes())
        self.assertEqual(u.current()[1], VERSION)
        self.assert_session()
        backup, = (u.STATE / "backups").iterdir()
        self.assertEqual((backup / "maracuja").read_bytes(), OLD.read_bytes())
        self.assertEqual((backup / "server.env").read_bytes(), self.config)
        self.assertTrue((backup / "data/maracuja.sqlite").is_file())

    def test_wrong_version_rolls_back_and_quarantines(self):
        sha = "b"*40
        with self.assertRaisesRegex(RuntimeError, "Versão inesperada"):
            u.activate(u.current(), sha, "99.0.0", NEW.read_bytes())
        self.assertEqual(u.BIN.read_bytes(), OLD.read_bytes())
        self.assert_session()
        with patch.object(u, "head", return_value=sha):
            u.check()
        self.assertEqual(self.actions.count("stop"), 1)

    def test_backup_failure_restarts_existing_service(self):
        with patch.object(u.shutil, "copytree", side_effect=OSError("disk full")):
            with self.assertRaisesRegex(OSError, "disk full"):
                u.activate(u.current(), "c"*40, VERSION, NEW.read_bytes())
        self.assertEqual(u.BIN.read_bytes(), OLD.read_bytes())
        self.assertFalse(list((u.STATE / "backups").iterdir()))
        self.assert_session()

    def test_git_and_gates(self):
        self.repo.mkdir()
        def run(*args):
            subprocess.run(["git", *args], cwd=self.repo, check=True)
        run("init", "-q", "-b", "main")
        def publish(v):
            (self.repo / "Cargo.toml").write_text(f'[package]\nname="maracuja"\nversion="{v}"\n')
            run("add", "Cargo.toml")
            run("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", v)
        self.assertGreater(u.stable("0.10.0"), u.stable("0.9.9"))
        with patch.object(u, "build") as build:
            for v in ("0.0.1", u.current()[1], "99.0.0-beta.1"):
                publish(v)
                u.check()
            build.assert_not_called()
            publish("99.0.0")
            with patch.object(u, "activate") as activate:
                prior = u.git("--git-dir=repo.git", "rev-parse", u.MAIN)
                self.assertEqual(u.probe(), (u.head(), "99.0.0"))
                self.assertEqual(prior, u.git("--git-dir=repo.git", "rev-parse", u.MAIN))
                activate.assert_not_called()
                build.assert_not_called()
            build.side_effect = RuntimeError("build failed")
            with self.assertRaisesRegex(RuntimeError, "build failed"):
                u.check()
            u.check()
            build.assert_called_once()
            (u.STATE / "build-attempt").unlink()
            build.side_effect = lambda _: publish("99.0.1")
            u.check()
        self.assertNotIn("stop", self.actions)
        self.assert_session()


if __name__ == "__main__":
    unittest.main(verbosity=2)
