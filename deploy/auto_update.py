"""Automatic upgrades of an existing Maracujá installation on Ubuntu 24.04 x86_64."""
import fcntl
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib

ETC = Path("/etc/maracuja")
BIN = Path("/opt/maracuja/maracuja")
DATA = Path("/var/lib/maracuja")
STATE = Path("/var/lib/maracuja-updater")
UNITS = Path("/etc/systemd/system")
PORT = 8713
REPO = "git@github.com:seatrunk/maracuja.git"
MAIN = "refs/heads/main"
# https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints
HOST_KEY = b"github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n"
SERVICE = b"""[Unit]
Description=Check for Maracuja releases
After=network-online.target maracuja.service
Wants=network-online.target

[Service]
Type=oneshot
UMask=0077
TimeoutStartSec=45min
ExecStart=/usr/bin/python3 -I -u /opt/maracuja/auto_update.py check
"""
TIMER = b"""[Unit]
Description=Check for Maracuja releases every five minutes

[Timer]
OnActiveSec=30s
OnUnitInactiveSec=5min
AccuracySec=15s

[Install]
WantedBy=timers.target
"""
PREPARE = """
rm -rf source
mkdir source
tar --no-same-owner -xf - -C source
if ! test -x "$HOME/.cargo/bin/rustup"; then
    curl --proto '=https' --tlsv1.2 -fsS https://sh.rustup.rs -o rustup.sh
    sh rustup.sh -y --profile minimal --no-modify-path --default-toolchain stable
fi
cd source
cargo +stable fetch --locked --target x86_64-unknown-linux-gnu
"""
COMPILE = """
cd source
cargo +stable build --offline --release --locked
cargo +stable test --offline --release --locked
/usr/bin/python3 -I tests/api.py
"""


def replace(path, content, mode=0o600):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(content)
            f.flush()
            os.fchmod(f.fileno(), mode)
            os.fsync(f.fileno())
            tmp.replace(path)
        finally:
            tmp.unlink(missing_ok=True)


def git(*args):
    ssh = ("ssh -F /dev/null -o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes "
           "-o GlobalKnownHostsFile=/dev/null -o ConnectTimeout=12 "
           f"-o UserKnownHostsFile={STATE}/known_hosts -i {ETC}/update_ed25519")
    return subprocess.check_output(
        ["git", *args], cwd=STATE, timeout=90,
        env=dict(PATH="/usr/bin:/bin", HOME=str(STATE), GIT_CONFIG_NOSYSTEM="1",
                 GIT_TERMINAL_PROMPT="0", GIT_SSH_COMMAND=ssh))


def head():
    sha, ref = git("ls-remote", "--exit-code", REPO, MAIN).decode().split()
    if not re.fullmatch("[0-9a-f]{40}(?:[0-9a-f]{24})?", sha) or ref != MAIN:
        raise RuntimeError("Resposta Git inválida.")
    return sha


def candidate(sha):
    repo = "--git-dir=repo.git"
    if not (STATE / "repo.git").exists():
        algorithm = "sha256" if len(sha) == 64 else "sha1"
        git("init", "--bare", "-q", "--object-format=" + algorithm, "repo.git")
    cached = git(repo, "branch", "--list", "main", "--format=%(objectname)").strip()
    if cached != sha.encode():
        git(repo, "fetch", "--quiet", "--no-tags", "--no-recurse-submodules",
            "--depth=1", REPO, "+" + MAIN + ":" + MAIN)
    if git(repo, "rev-parse", MAIN).decode().strip() != sha:
        raise RuntimeError("A main mudou. Aguardando a próxima verificação.")
    manifest = git(repo, "show", sha + ":Cargo.toml").decode()
    package = tomllib.loads(manifest)["package"]
    if package["name"] != "maracuja":
        raise RuntimeError("Projeto inesperado.")
    return package["version"]


def stable(version):
    if re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", version):
        return tuple(map(int, version.split(".")))


def sandbox(stage, command, archive=b"", capture=False):
    home = "/var/cache/maracuja-build"
    properties = [
        "DynamicUser=yes", "User=maracuja-build", "CacheDirectory=maracuja-build",
        "CacheDirectoryMode=0700", "WorkingDirectory=" + home, "ProtectSystem=strict",
        "ProtectHome=yes", "PrivateTmp=yes", "PrivateDevices=yes", "NoNewPrivileges=yes",
        "InaccessiblePaths=-/etc/maracuja -/var/lib/maracuja -/var/lib/maracuja-updater",
        "MemoryMax=2G", "CPUQuota=150%", "Nice=10", "RuntimeMaxSec=30min",
        "TasksMax=128", "UMask=0077", "PartOf=maracuja-update.service"]
    if stage != "prepare":
        properties.append("PrivateNetwork=yes")
    args = ["systemd-run", "--quiet", "--wait", "--pipe", "--collect",
            "--expand-environment=no", "--unit=maracuja-build-" + stage]
    for prop in properties:
        args.extend(["-p", prop])
    args += ["/usr/bin/env", "-i", "HOME=" + home, "PATH=" + home + "/.cargo/bin:/usr/bin:/bin",
             "CARGO_BUILD_JOBS=2", *command]
    return subprocess.run(args, input=archive, check=True,
                          stdout=subprocess.PIPE if capture else sys.stderr).stdout


def build(sha):
    archive = git("--git-dir=repo.git", "archive", sha)
    sandbox("prepare", ["/bin/bash", "-euc", PREPARE], archive)
    sandbox("test", ["/bin/bash", "-euc", COMPILE])
    # Export a bounded regular executable without root reading paths in the build cache.
    binary = sandbox("export", ["/usr/bin/head", "-c", "33554433",
                                "source/target/release/maracuja"], capture=True)
    if not binary.startswith(b"\x7fELF\x02\x01") or len(binary) > 32 * 1024 * 1024:
        raise RuntimeError("Executável inválido.")
    return binary


def service(action):
    subprocess.run(["systemctl", action, "--quiet", "maracuja.service"], check=True)


def health(host, expected=None):
    for _ in range(15):
        conn = http.client.HTTPConnection("127.0.0.1", PORT, timeout=2)
        try:
            conn.request("GET", "/api/session", headers={"Host": host, "X-Forwarded-Proto": "https"})
            response = conn.getresponse()
            data = json.loads(response.read(4096))
            if response.status == 200 and data.get("first") is False:
                version = data.get("version", "0.3.0")  # Last release without version reporting.
                if not stable(version) or (expected and version != expected):
                    raise RuntimeError("Versão inesperada no teste de saúde.")
                return version
        except (OSError, http.client.HTTPException, ValueError):
            pass
        finally:
            conn.close()
        time.sleep(.4)
    raise RuntimeError("O serviço não confirmou a conta existente.")


def current():
    if not BIN.is_file() or not (DATA / "maracuja.sqlite").is_file():
        raise RuntimeError("Esperada uma instalação do Maracujá com conta criada.")
    config = (ETC / "server.env").read_bytes()
    match = re.search(r"^MARACUJA_PUBLIC_ORIGIN=https://([a-zA-Z0-9.-]+)$", config.decode(), re.M)
    if not match:
        raise RuntimeError("Confira MARACUJA_PUBLIC_ORIGIN em server.env.")
    host = match[1]
    service("is-active")
    return host, health(host), config


def activate(before, sha, version, binary):
    host, previous, config = before
    backups = STATE / "backups"
    backups.mkdir(exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="auto-" + str(time.time_ns()) + "-", dir=backups))
    replace(backup / "maracuja", BIN.read_bytes(), 0o755)
    replace(backup / "server.env", config)
    # Reserve a rollback on the same filesystem before stopping. No allocation on failure.
    rollback = BIN.with_name(".maracuja-previous")
    rollback.unlink(missing_ok=True)
    os.link(BIN, rollback)
    copied = False
    try:
        service("stop")
        shutil.copytree(DATA, backup / "data", symlinks=True)
        copied = True
        print("Backup privado em", backup)
        replace(BIN, binary, 0o755)
        service("start")
        health(host, version)
        time.sleep(1)
        service("is-active")
        health(host, version)
    except BaseException:
        print("Falha na ativação. Restaurando o executável anterior.", file=sys.stderr)
        try:
            rollback.replace(BIN)
            if not copied:
                shutil.rmtree(backup, ignore_errors=True)
            service("reset-failed")
            service("restart")
            health(host, previous)
            print("Executável anterior confirmado.")
        finally:
            replace(STATE / "failed", sha.encode())
        raise
    finally:
        rollback.unlink(missing_ok=True)
    print(f"Maracujá {version} ativo ({sha[:12]}).")
    (STATE / "failed").unlink(missing_ok=True)
    for stale in sorted(backups.glob("auto-*"))[:-3]:
        shutil.rmtree(stale)


def check():
    before = current()
    sha = head()
    failed = STATE / "failed"
    if failed.exists() and failed.read_text() == sha:
        print("Ativação já falhou neste commit. Aguardando outro commit.")
        return
    version = candidate(sha)
    if not stable(version) or stable(version) <= stable(before[1]):
        print("Nenhuma atualização estável disponível.")
        return
    attempt = STATE / "build-attempt"
    if attempt.exists() and attempt.read_text() == sha and 0 <= time.time() - attempt.stat().st_mtime < 3600:
        print("Último build incompleto. Nova tentativa após uma hora.")
        return
    print(f"Preparando Maracujá {version} ({sha[:12]}).")
    replace(attempt, sha.encode())
    binary = build(sha)
    attempt.unlink()
    if head() != sha or current() != before:
        print("O código ou o serviço mudou durante o build. Atualização adiada.")
        return
    activate(before, sha, version, binary)


def install():
    if not sys.stdin.isatty() or os.uname().machine != "x86_64":
        raise SystemExit("Use um terminal privado na VPS x86_64.")
    for tool in ("git", "ssh", "ssh-keygen", "cc", "curl", "tar", "systemd-run"):
        if not shutil.which(tool):
            raise SystemExit("Dependência ausente: " + tool)
    current()
    STATE.mkdir(mode=0o700, exist_ok=True)
    replace(STATE / "known_hosts", HOST_KEY)
    key = ETC / "update_ed25519"
    if not key.exists():
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "",
                        "-C", "maracuja-vps", "-f", str(key)], check=True)
    print("Cadastre esta chave pública em https://github.com/seatrunk/maracuja/settings/keys/new")
    print("Título sugerido: maracuja-vps. Deixe Allow write access desmarcado.")
    print(key.with_suffix(".pub").read_text())
    input("Depois de salvar no GitHub, pressione Enter para testar e ativar. ")
    print("Acesso à main confirmado em", head()[:12])
    replace(BIN.parent / "auto_update.py", Path(__file__).read_bytes())
    replace(UNITS / "maracuja-update.service", SERVICE, 0o644)
    replace(UNITS / "maracuja-update.timer", TIMER, 0o644)
    subprocess.run(["systemctl", "daemon-reload"], check=True)
    subprocess.run(["systemctl", "enable", "--now", "maracuja-update.timer"], check=True)
    print("Timer ativado. Primeira consulta em até 45 segundos.")
    print("Acompanhe com sudo journalctl -fu maracuja-update.service")


def interrupted(*_):
    raise InterruptedError("Atualização interrompida.")


if __name__ == "__main__":
    if os.geteuid() or sys.argv[1:] not in (["install"], ["check"]):
        raise SystemExit("Execute sudo python3 -I auto_update.py install")
    os.umask(0o077)
    os.chdir("/")
    with open("/run/maracuja-install.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if sys.argv[1] == "install":
            install()
        else:
            signal.signal(signal.SIGTERM, interrupted)
            check()
