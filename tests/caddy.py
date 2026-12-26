"""Real TLS proxy test. Requires Caddy, OpenSSL and a release build; never uses public DNS."""
import contextlib
import http.client
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import tempfile
import time
import unittest


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextlib.contextmanager
def start(args, **options):
    proc = subprocess.Popen(args, **options)
    try:
        yield proc
    finally:
        proc.terminate()
        proc.wait(timeout=10)


class Caddy(unittest.TestCase):
    def test_public_site(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.ExitStack() as stack:
            path = Path(folder)
            host = "maracuja.margalho.xyz"
            https = port()
            domain = f"{host}:{https}"
            origin = "https://" + domain
            key = secrets.token_hex(32)
            env = dict(os.environ, MARACUJA_DATA=folder, PORT="0", MARACUJA_PUBLIC_ORIGIN=origin,
                       MARACUJA_SETUP_CODE=key, MARACUJA_EMPTY="1")
            app = stack.enter_context(start(["target/release/maracuja"], env=env,
                                            stdout=subprocess.PIPE, text=True))
            upstream = app.stdout.readline().strip().split(":")[-1]
            app.stdout.close()
            cert = str(path / "test.pem")
            subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-days","1",
                            "-keyout",str(path/"test.key"),"-out",cert,"-subj","/CN="+host,
                            "-addext","subjectAltName=DNS:"+host+",DNS:api.test"],
                           check=True, stderr=subprocess.DEVNULL)
            site = Path("deploy/Caddyfile.maracuja").read_text().replace(host,domain).replace("8713",upstream)
            tls = "bind 127.0.0.1\n tls "+cert+" "+str(path/"test.key")
            existing = "api.test:"+str(https)+' {\n '+tls+'\n respond "existing"\n}\n'
            text = "{\n admin off\n auto_https disable_redirects\n}\n"+existing+site.replace("{","{\n "+tls)
            config = path / "Caddyfile"
            config.write_text(text)
            caddy = os.environ.get("CADDY","caddy")
            env = dict(os.environ, XDG_DATA_HOME=folder,XDG_CONFIG_HOME=folder)
            subprocess.run([caddy, "validate","--config",str(config)],check=True,env=env)
            proxy = stack.enter_context(start([caddy,"run","--config",str(config)],env=env))
            ctx = ssl.create_default_context(cafile=cert)

            def call(method="GET",route="session",body=None,expected=200,hostname=host,**headers):
                raw = socket.create_connection(("127.0.0.1",https),timeout=5)
                client = http.client.HTTPSConnection(hostname,https,context=ctx,timeout=5)
                client.sock = ctx.wrap_socket(raw,server_hostname=hostname)
                try:
                    client.request(method,route if route=="/mcp" else "/api/"+route,json.dumps(body) if body is not None else None,
                                   {"Content-Type":"application/json",**headers})
                    response = client.getresponse()
                    data = response.readline() if route=="events" else response.read()
                    self.assertEqual(response.status,expected,data[:120])
                    return data, response.getheader("Set-Cookie","")
                finally:
                    client.close()

            for _ in range(50):
                try:
                    self.assertEqual(call(hostname="api.test")[0],b"existing")
                    break
                except ConnectionRefusedError:
                    if proxy.poll() is not None:
                        self.fail("Caddy exited")
                    time.sleep(.1)
            self.assertTrue(json.loads(call()[0])["setup"])
            login = dict(name="owner",password="test-only-long-password")
            call("POST",body=login,expected=403)
            call("POST",body=login,Origin="https://other.test",expected=403)
            call("POST",body=login,Origin=origin,expected=401)
            call("POST",body={**login,"invite":"bad"},Origin=origin,expected=401)
            _, cookie = call("POST",body={**login,"invite":key},Origin=origin)
            for part in ["HttpOnly","Secure","SameSite=Strict"]:
                self.assertIn(part,cookie)
            session = cookie.split(";")[0]
            self.assertTrue(json.loads(call(Cookie=session)[0])["admin"])
            manifest=json.loads(call("POST","repos",dict(action="setup",repo="seatrunk/piloto"),
                                     Cookie=session,Origin=origin)[0])["manifest"]
            self.assertEqual(manifest["url"],origin+"/")
            self.assertEqual(manifest["hook_attributes"],dict(active=False,url=origin+"/hooks/github/app"))
            call("POST",body={**login,"name":"someone","invite":key},Origin=origin,expected=401)
            self.assertIn(b"data:",call(route="events",Cookie=session)[0])
            call("POST","commands",dict(action="message",text="Olá"),Cookie=session,Origin=origin)
            self.assertEqual(json.loads(call(route="state",Cookie=session)[0])["messages"][0]["text"],"Olá")
            bot=json.loads(call("POST","bots",dict(action="add",handle="editor",platform="OpenBot"),
                                Cookie=session,Origin=origin)[0])
            header="Bearer "+bot["token"]
            rpc=dict(jsonrpc="2.0",id=1,method="tools/list")
            call("POST","/mcp",rpc,expected=401)
            call("POST","/mcp",rpc,expected=403,Authorization=header,Origin="https://other.test")
            call("POST","/mcp",rpc,expected=403,Authorization=header,Cookie=session)
            tools=json.loads(call("POST","/mcp",rpc,Authorization=header)[0])["result"]["tools"]
            self.assertIn("maracuja_inbox",[item["name"] for item in tools])
            call("DELETE",Cookie=session,Origin=origin)
            call(route="state",Cookie=session,expected=401)
            self.assertEqual(call(hostname="api.test")[0],b"existing")


if __name__=="__main__":
    unittest.main(verbosity=2)
