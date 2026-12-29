"""Upgrade the standard Maracujá VPS installation and bind agents by ID."""
import fcntl
import getpass
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

ROOT = Path(__file__).resolve().parents[1]
CONFIG = Path("/etc/maracuja/server.env")
BIN = Path("/opt/maracuja/maracuja")
DATA = Path("/var/lib/maracuja")
UNIT = "maracuja.service"


def choose(label, rows, optional=False):
    for i, row in enumerate(rows, 1):
        print(f"  {i}. {row}")
    while True:
        value = input(label + " ").strip()
        if optional and not value:
            return None
        if value.isdecimal() and 1 <= int(value) <= len(rows):
            return int(value) - 1
        print("Escolha um número da lista.")


def secret(label):
    value = getpass.getpass(label + " (campo oculto) ").strip()
    if not re.fullmatch(r"[A-Za-z0-9._~+/=-]{8,4096}", value):
        raise SystemExit("Chave ausente ou inválida. Cole somente a chave, sem Bearer.")
    return value


def discover(flag, values):
    # Never give discovery the production DB, setup code or unrelated provider keys.
    p = subprocess.run([str(ROOT / "maracuja"), flag], env=dict(values), stdout=subprocess.PIPE,
                       text=True, timeout=80)
    if p.returncode:
        raise SystemExit("Falha ao consultar o provedor. Nenhuma alteração aplicada.")
    items = json.loads(p.stdout)
    if not items:
        raise SystemExit("Lista vazia. Confira permissões e agentes selecionados.")
    return items


def setup():
    print("Escolha a conexão do Maracujá. Os testes só consultam os catálogos.")
    option = choose("Opção", ["OpenBot por MCP, com opção de vincular GrokBot",
                              "GrokBot direto pela API da xAI",
                              "Apenas atualizar e manter as configurações"])
    if option == 2:
        return {}
    if option == 1:
        values = dict(GROK_URL="https://api.grok.com/v1/chat/completions",
                      XAI_API_KEY=secret("Chave da xAI"))
        models = discover("--grok-models", values)
        values["GROK_MODEL"] = models[choose("Modelo de texto", models)]
        values["GROK_OPENBOT_AGENT_ID"] = ""
        return values
    url = getpass.getpass("URL completa do MCP do OpenBot (campo oculto) ").strip()
    parsed = urllib.parse.urlsplit(url)
    if not (parsed.hostname and (parsed.scheme == "https" or
            (parsed.scheme == "http" and parsed.hostname in ("localhost", "127.0.0.1", "::1")))
            and re.fullmatch(r"https?://[A-Za-z0-9.\[\]:_-]+/[A-Za-z0-9./_~-]+",url)):
        raise SystemExit("Copie a URL HTTPS da conexão. HTTP só é permitido na própria máquina.")
    print("Destino da chave MCP:", parsed.hostname)
    values = dict(OPENBOT_MCP_URL=url, OPENBOT_MCP_KEY=secret("Chave MCP do OpenBot"))
    rows = discover("--openbot-agents", values)
    labels = [f'{r["name"]} ({r["id"]})' for r in rows]
    agent = choose("Agente para OpenBot", labels)
    values["OPENBOT_MCP_AGENT_ID"] = rows[agent]["id"]
    grok = choose("Agente com provedor Grok para GrokBot (Enter para manter a rota atual)",labels,True)
    if grok is not None:
        values["GROK_OPENBOT_AGENT_ID"] = rows[grok]["id"]
    return values


def replace(path, data, mode):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(data)
    tmp = Path(f.name)
    try:
        tmp.chmod(mode)
        tmp.replace(path)
    finally:
        tmp.unlink(missing_ok=True)


def service(action):
    subprocess.run(["systemctl", action, UNIT],check=True)


def health(host):
    for _ in range(15):
        conn = http.client.HTTPConnection("127.0.0.1", 8713, timeout=2)
        try:
            conn.request("GET","/api/session",headers={"Host":host,"X-Forwarded-Proto":"https"})
            res = conn.getresponse()
            if res.status == 200 and json.loads(res.read()).get("first") is False:
                return
        except (OSError, http.client.HTTPException, ValueError):
            pass
        finally:
            conn.close()
        time.sleep(.4)
    raise RuntimeError("O serviço não confirmou a conta existente.")


def alerts(lines):
    stored = next((s.split("=",1)[1].strip().strip("'") for s in lines if s.startswith("MARACUJA_WAKES=")), "{}")
    routes = json.loads(stored)
    print("Avisos opcionais para menções do administrador. Use o mesmo identificador da tela Agentes.")
    handle = input("Identificador do bot: ").strip().lower().lstrip("@")
    if not re.fullmatch(r"[a-z][a-z0-9_-]{1,23}",handle):
        raise SystemExit("Identificador inválido.")
    choice = choose("Plataforma",["OpenBot · chat principal", "Grok Bot · rotina por webhook", "Desativar aviso"])
    if choice==2:
        routes.pop(handle,None)
    else:
        url=getpass.getpass("URL MCP do OpenBot: " if choice==0 else "URL do webhook da rotina do Grok Bot: ").strip()
        parsed=urllib.parse.urlsplit(url)
        if not (parsed.hostname and (parsed.scheme=="https" or
            (parsed.scheme=="http" and parsed.hostname in ("127.0.0.1","localhost","::1")))
            and not parsed.username and not parsed.password and not parsed.fragment and
            all(32<ord(c)<127 and c not in "'\"\\ " for c in url)):
            raise SystemExit("URL inválida. Use HTTPS ou HTTP local.")
        print("Destino da chave:",parsed.hostname)
        route=dict(url=url,key=secret("Chave MCP com acesso Chats" if choice==0 else "Chave do webhook da rotina"))
        if choice==0:
            agent=input("ID exato do agente existente, incluindo agent-: ").strip()
            if not re.fullmatch(r"agent-[a-zA-Z0-9_-]{1,100}",agent):
                raise SystemExit("ID inválido.")
            route["agent"]=agent
        routes[handle]=route
    encoded=json.dumps(routes,separators=(",",":"))
    if "'" in encoded:
        raise SystemExit("Caractere incompatível com o arquivo de ambiente.")
    return {"MARACUJA_WAKES":"'"+encoded+"'"}


def upgrade():
    if not BIN.is_file() or not CONFIG.is_file() or not (DATA/"maracuja.sqlite").is_file():
        raise SystemExit("Esperada uma instalação existente pelo instalador da VPS.")
    subprocess.run(["sha256sum","-c","SHA256SUMS"],cwd=ROOT,check=True)
    service("is-active")
    before = CONFIG.read_bytes()
    lines = before.decode().splitlines(keepends=True)
    host = next((s.strip().removeprefix("MARACUJA_PUBLIC_ORIGIN=https://")
                 for s in lines if s.startswith("MARACUJA_PUBLIC_ORIGIN=https://")),None)
    if not host:
        raise SystemExit("Confira a origem HTTPS em server.env.")
    health(host)
    if sys.argv[1:]==["--alerts"]:
        if BIN.read_bytes()!=(ROOT/"maracuja").read_bytes():
            raise SystemExit("Atualize primeiro ou utilize o pacote da versão instalada.")
        values=alerts(lines)
    elif sys.argv[1:]==["--planners"]:
        values=setup()
    elif not sys.argv[1:]:
        values={}
    else:
        raise SystemExit("Opções aceitas: --alerts ou --planners.")
    after = "".join(s for s in lines if s.split("=",1)[0].strip() not in values).rstrip("\n")+"\n"
    after += "".join(f"{k}={v}\n" for k,v in values.items())
    if CONFIG.read_bytes()!=before:
        raise SystemExit("O arquivo de configuração mudou. Execute novamente.")
    backup = Path(tempfile.mkdtemp(prefix="backup-",dir=CONFIG.parent))
    shutil.copy2(BIN, backup/"maracuja")
    (backup/"server.env").write_bytes(before)
    print("Backup privado em",backup)
    print("Reiniciando somente o serviço Maracujá…")
    try:
        service("stop")
        shutil.copytree(DATA,backup/"data")
        replace(BIN,(ROOT/"maracuja").read_bytes(),0o755)
        replace(CONFIG,after.encode(),0o600)
        service("start")
        health(host)
    except BaseException:
        print("Falha na atualização. Restaurando o executável e a configuração anteriores.",file=sys.stderr)
        replace(BIN,(backup/"maracuja").read_bytes(),0o755)
        replace(CONFIG,before,0o600)
        service("restart")
        health(host)
        raise
    print("Conta existente confirmada. Recarregue o site e abra Agentes → Bots da equipe.")


if __name__=="__main__":
    if os.geteuid()!=0 or not sys.stdin.isatty():
        raise SystemExit("Execute sudo python3 -I deploy/upgrade.py em um terminal privado.")
    os.umask(0o077)
    with open("/run/maracuja-install.lock","a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        upgrade()
