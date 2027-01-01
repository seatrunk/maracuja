"""Integration tests of the release binary with isolated SQLite and local protocol fixtures."""
from contextlib import closing
import base64
import http.client
import hashlib
import hmac
import http.server
import json
import os
import queue
import re
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time
import unittest
import urllib.parse


class Provider(http.server.BaseHTTPRequestHandler):
    pairing_code = "AUTO-TESTONLY1234"

    def log_message(self, *args):
        pass

    def reply(self, obj, status=200, event=False):
        self.send_response(status)
        self.send_header("Content-Type", "text/event-stream" if event else "application/json")
        self.send_header("Mcp-Session-Id", "session-123")
        self.end_headers()
        if event:
            self.wfile.write(b"event: message\ndata: ")
        self.wfile.write(json.dumps(obj).encode() + b"\n\n")

    def do_POST(self):
        body=self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/oauth/mcp/token":
            form = {k: v[0] for k, v in urllib.parse.parse_qs(body.decode()).items()}
            saved = getattr(self.server, "t3_auth", None) or {}
            verifier = form.get("code_verifier", "")
            challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
            if (
                form.get("grant_type") != "authorization_code"
                or form.get("code") != "t3-auth-code-1"
                or form.get("client_id") != saved.get("client_id")
                or form.get("redirect_uri") != saved.get("redirect_uri")
                or form.get("resource") != saved.get("resource")
                or challenge != saved.get("code_challenge")
            ):
                return self.reply({"error": "invalid_grant", "error_description": "Invalid PKCE or code"}, 400)
            self.server.calls.append(("t3:oauth_token", form))
            return self.reply({
                "access_token": "t3mcp-payload.signature",
                "token_type": "Bearer",
                "expires_in": 2592000,
                "scope": "orchestration:read orchestration:operate",
            })
        if self.path == "/oauth/mcp/revoke":
            form = {k: v[0] for k, v in urllib.parse.parse_qs(body.decode()).items()}
            self.server.calls.append(("t3:revoke", form))
            self.send_response(200)
            self.end_headers()
            return
        data=json.loads(body)
        if self.path == "/oauth/mcp/register":
            self.server.calls.append(("t3:oauth_register", data))
            return self.reply({
                "client_id": "t3-client-1",
                "client_name": data.get("client_name", "MCP"),
                "redirect_uris": data.get("redirect_uris", []),
                "grant_types": ["authorization_code"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            }, 201)
        if self.path == "/oauth/mcp/decision":
            dec = data.get("decision", {})
            auth = data.get("authorization", {})
            if dec.get("_tag") != "pairing-code" or dec.get("code") != self.pairing_code or dec.get("access") != "auto":
                return self.reply({"message": "The code is invalid or expired."}, 400)
            self.server.t3_auth = auth
            self.server.calls.append(("t3:oauth_decision", dec))
            qs = urllib.parse.urlencode({
                "code": "t3-auth-code-1",
                "state": auth.get("state", ""),
                "iss": f"http://127.0.0.1:{self.server.server_port}",
            })
            return self.reply({"redirectTo": f"{auth['redirect_uri']}?{qs}"})
        if self.path == "/t3code/mcp":
            if self.headers.get("Authorization") != "Bearer t3mcp-payload.signature":
                return self.reply({}, 401)
            method = data["method"]
            if method == "initialize":
                if data["params"].get("protocolVersion") != "2025-06-18":
                    return self.reply({}, 400)
                return self.reply(dict(id=1, jsonrpc="2.0", result=dict(protocolVersion="2025-06-18")))
            if self.headers.get("Mcp-Session-Id") != "session-123" or self.headers.get("Mcp-Protocol-Version") != "2025-06-18":
                return self.reply({}, 400)
            if method == "notifications/initialized":
                return self.reply({}, 202)
            if getattr(self.server, "external_t3", False):
                return self.external_t3(data)
            if method == "tools/list":
                return self.reply(dict(id=data["id"], jsonrpc="2.0", result=dict(tools=[
                    dict(name="t3_project_list"),
                    dict(name="t3_create_threads"),
                    dict(name="t3_thread_send"),
                    dict(name="t3_thread_wait"),
                    dict(name="t3_thread_read"),
                    dict(name="t3_thread_interrupt"),
                ])))
            if method == "tools/call":
                name = data["params"]["name"]
                args = data["params"]["arguments"]
                self.server.calls.append(("t3code:" + name, args))
                if name == "t3_project_list":
                    if getattr(self.server, "discovering", None):
                        self.server.discovering.set()
                        self.server.resume.wait(timeout=4)
                    obj = dict(projects=[dict(id="proj-real-1", title="Maracujá", workspaceRoot="/srv/maracuja")], nextCursor=None)
                elif name == "t3_create_threads":
                    if getattr(self.server, "lose_receipt", False):
                        self.close_connection = True
                        return
                    th = args["threads"][0]
                    if th["target"].get("projectId") != "proj-real-1":
                        return self.reply({}, 400)
                    obj = dict(threads=[dict(threadId="thr-real-99", runId="run-1", status="running", title="Implementar cache")])
                elif name == "t3_thread_send":
                    if args.get("threadId") != "thr-real-99" or not args.get("message"):
                        return self.reply({}, 400)
                    obj = dict(threadId="thr-real-99", runId="run-2", status="running", delivery="started")
                elif name == "t3_thread_wait":
                    if args.get("threadId") != "thr-real-99":
                        return self.reply({}, 400)
                    obj = dict(threadId="thr-real-99", runId=args.get("runId"), status="idle", timedOut=False)
                elif name == "t3_thread_read":
                    if args.get("threadId") != "thr-real-99":
                        return self.reply({}, 400)
                    send_count = sum(1 for c in self.server.calls if c[0] == "t3code:t3_thread_send")
                    txt = "T3 respondeu na mesma thread!" if send_count else "T3 respondeu automaticamente!"
                    obj = dict(
                        thread=dict(threadId="thr-real-99", title="Maracujá"),
                        items=[dict(position=1, role="assistant", text=txt)],
                    )
                elif name == "t3_thread_interrupt":
                    if args.get("threadId") != "thr-real-99" or args.get("stop") is not True:
                        return self.reply({}, 400)
                    obj = dict(threadId="thr-real-99", runId="run-2", status="interrupt_requested")
                else:
                    return self.reply({}, 400)
                return self.reply(dict(id=data["id"], jsonrpc="2.0", result=dict(structuredContent=obj)))
            return self.reply({}, 400)
        if self.path=="/v1/webhooks/agent":
            timestamp=self.headers["X-OpenBot-Timestamp"]
            event=self.headers["X-OpenBot-Delivery-Id"]
            signature=self.headers["X-OpenBot-Signature"]
            key=b"whsec_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
            expected=hmac.new(key,f"{timestamp}.{event}.".encode()+body,hashlib.sha256).hexdigest()
            if not hmac.compare_digest("sha256="+expected,signature or ""):
                return self.reply({"error":"PRIVATE-WEBHOOK-ERROR"},401)
            if abs(int(timestamp)-time.time())>300 or not re.fullmatch("[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,255}",event):
                return self.reply({},400)
            self.server.calls.append(("webhook",dict(event=event,body=data)))
            if hasattr(self.server,"on_event"):
                self.server.on_event(data)
            return self.reply({},202)
        if self.path in ("/anthropic/messages", "/custom/v1/messages"):
            if self.headers.get("x-api-key") != "test-provider" or self.headers.get("anthropic-version") != "2023-06-01":
                return self.reply({}, 401)
            self.server.calls.append(("anthropic", data))
            return self.reply({
                "content": [{"type": "text", "text": "Claude respondeu: " + data["model"]}],
                "usage": {"input_tokens": 120, "output_tokens": 30},
            })
        if self.headers.get("Authorization") != "Bearer test-provider":
            return self.reply({}, 401)
        if self.path == "/grok-hook":
            self.server.calls.append(("grok-hook", data))
            return self.reply({"ok": True}, 202)
        if self.path in ("/openai/chat/completions", "/custom/v1/chat/completions"):
            self.server.calls.append(("openai", data))
            if data["model"] == "empty-response":
                return self.reply({"choices": [{"message": {"content": "  "}}]})
            msgs = data["messages"]
            if any("roteiro curto" in str(m.get("content")) for m in msgs if m.get("role")=="user"):
                prompt=dict(text="Planejamento",questions=[dict(type="text",label="Qual é o foco?")])
                return self.reply({"choices":[{"message":{"content":json.dumps(prompt)}}],
                                   "usage":{"total_tokens":80}})
            has_tool_reply = any(m.get("role") == "tool" for m in msgs)
            if not has_tool_reply and data.get("tools") and any("criar tarefa" in str(m.get("content", "")).lower() for m in msgs):
                return self.reply({
                    "choices": [{
                        "message": {
                            "content": "",
                            "tool_calls": [{
                                "id": "call_1",
                                "type": "function",
                                "function": {
                                    "name": "maracuja_create",
                                    "arguments": json.dumps({"title": "Tarefa criada pelo bot BYOK", "requestId": "byok-tool-1"}),
                                },
                            }],
                        }
                    }],
                    "usage": {"total_tokens": 90},
                })
            return self.reply({
                "choices": [{"message": {"content": "OpenAI respondeu com " + data["model"]}}],
                "usage": {"total_tokens": 110},
            })
        if self.path == "/t3/mcp":
            method = data["method"]
            if method == "initialize":
                return self.reply(dict(id=1, jsonrpc="2.0", result=dict(protocolVersion="2025-11-25")))
            if method == "notifications/initialized":
                return self.reply({}, 202)
            if method == "tools/list":
                return self.reply(dict(id=data["id"], jsonrpc="2.0", result=dict(tools=[
                    dict(name="list_projects"),
                    dict(name="start_thread"),
                    dict(name="message_thread"),
                    dict(name="stop_thread"),
                ])))
            if method == "tools/call":
                name = data["params"]["name"]
                args = data["params"]["arguments"]
                self.server.calls.append(("t3:" + name, args))
                if name == "list_projects":
                    obj = dict(projects=[dict(id="proj-1", name="maracuja")])
                elif name == "start_thread":
                    obj = dict(threadId="thr-42", summary="Thread iniciada no T3")
                elif name == "message_thread":
                    obj = dict(summary="Mensagem entregue na thread thr-42")
                elif name == "stop_thread":
                    obj = dict(summary="Thread thr-42 interrompida")
                else:
                    return self.reply({}, 400)
                return self.reply(dict(id=data["id"], jsonrpc="2.0", result=dict(structuredContent=obj)))
            return self.reply({}, 400)
        if self.path == "/emails":
            self.server.mail=data
            if getattr(self.server,"fail_mail",False):
                return self.reply({"error":"sensitive-remote-error"},422)
            return self.reply({"id":"local-email"})
        if self.path == "/hook":
            self.server.calls.append(("hook",data))
            return self.reply({},202)
        if self.path == "/v1/mcp/team":
            if self.headers.get("Origin") or "text/event-stream" not in self.headers.get("Accept",""):
                return self.reply({},400)
            if data["method"]=="initialize":
                return self.reply(dict(id=1,jsonrpc="2.0",result=dict(protocolVersion="2025-11-25")))
            if self.headers.get("Mcp-Session-Id")!="session-123" or self.headers.get("Mcp-Protocol-Version")!="2025-11-25":
                return self.reply({},400)
            if data["method"]=="notifications/initialized":
                return self.reply({},202)
            if data["method"]=="tools/list":
                tools=[dict(name="list_agents")]
                if not getattr(self.server,"no_chats",False):
                    tools.append(dict(name="send_chat_message"))
                return self.reply(dict(id=data["id"],jsonrpc="2.0",result=dict(tools=tools)))
            if data["method"]!="tools/call":
                return self.reply({},400)
            name=data["params"]["name"]
            args=data["params"]["arguments"]
            self.server.calls.append((name,args))
            if name=="list_agents":
                result=dict(structuredContent=dict(agents=[
                    dict(id="agent-editor",name="Editor",busy=False),
                    dict(id="agent-grok",name="Grok",busy=True),
                    dict(id="agent-old",name="Old",deleting=True)]))
            elif name=="send_chat_message" and args["agentId"]=="agent-editor":
                if getattr(self.server,"deny_chat",False):
                    result=dict(isError=True,content=[dict(type="text",text="PRIVATE-REMOTE-ERROR")])
                else:
                    result=dict(structuredContent={"messageId":"chat-123"})
            elif name=="start_task":
                if not re.fullmatch("maracuja-[0-9a-f]{32}",args["requestId"]):
                    return self.reply({},400)
                self.server.awaiting=True
                result=dict(content=[dict(type="text",text=json.dumps(dict(
                    receipt="receipt-"+args["agentId"],taskRef="private-ref",state="queued")))])
            elif name=="wait_for_task":
                state="running" if self.server.awaiting else self.server.outcome
                self.server.awaiting=False
                result=dict(structuredContent=dict(state=state,receipt=args["receipt"] if state!="mismatch" else "other",
                                answer=getattr(self.server,"plan","plano de "+args["receipt"][8:]) if state!="running" else None))
            else:
                return self.reply({},400)
            return self.reply(dict(id=data["id"],jsonrpc="2.0",result=result),event=name=="start_task")
        if self.path == "/mcp":
            method = data["method"]
            if method == "initialize":
                return self.reply(dict(id=1, jsonrpc="2.0", result=dict(protocolVersion="2025-06-18")))
            if self.headers.get("Mcp-Session-Id") != "session-123":
                return self.reply({}, 400)
            if method == "notifications/initialized":
                self.server.ready = True
                return self.reply({}, 202)
            params = data["params"]
            if (self.server.ready and method == "tools/call" and params["name"] == "list_pull_requests"
                    and params["arguments"]["repo"] == "maracuja" and self.headers.get("X-MCP-Readonly") == "true"):
                result = dict(content=[dict(type="text", text=json.dumps([dict(number=13, title="Port")]))])
                return self.reply(dict(id=2, jsonrpc="2.0", result=result), event=True)
            if method=="tools/list":
                return self.reply(dict(id=2,jsonrpc="2.0",result=dict(tools=[
                    dict(name="merge_pull_request",inputSchema=dict(properties={"expectedHeadSha":{}}))])))
            name=params["name"]
            args=params["arguments"]
            writable=self.headers.get("X-MCP-Readonly")!="true"
            if args.get("repo")=="ausente" and name=="list_pull_requests":
                return self.reply(dict(id=data["id"],jsonrpc="2.0",result=dict(isError=True,
                    content=[dict(type="text",text="404 Not Found")])))
            if args.get("owner")!="seatrunk" or args.get("repo") not in ("maracuja","piloto"):
                return self.reply({},403)
            if name=="pull_request_read":
                obj=dict(head=dict(sha="a"*40),state="open",draft=False)
            elif writable:
                self.server.calls.append((name,args))
                obj=dict(success=True,merged=True)
            elif name=="list_issues":
                obj=dict(issues=[dict(number=72,title="Ajustar a busca")])
            elif name=="list_pull_requests":
                obj=dict(result=[dict(number=12,title="Revisar fila",head=dict(sha="a"*40),base=dict(ref="main"))])
            elif name=="list_commits":
                obj=[dict(sha="b"*40,commit=dict(message="Teste"))]
            elif name=="list_branches":
                obj=[dict(name="main")]
            elif name=="list_releases":
                obj=[dict(tag_name="v1")]
            elif name=="actions_list":
                obj=dict(workflow_runs=[dict(name="CI",id=13,conclusion="success")])
            elif name=="get_file_contents":
                obj=dict(content="texto do arquivo")
            else:
                return self.reply({},400)
            return self.reply(dict(id=data["id"],jsonrpc="2.0",result=dict(structuredContent=obj)))
        if self.path == "/v1/agents/test-bot/messages":
            if self.headers.get("OpenBot-Protocol-Version") != "7" or data["attachmentDraftIds"]:
                return self.reply({}, 400)
            self.server.marker = re.search(r"\[maracuja-[0-9a-f]+\]", data["text"])[0]
            return self.reply({"accepted": True}, 202)
        if self.path in ["/grok", "/chat/completions"]:
            if hasattr(self.server,"planner_prompts"):
                self.server.planner_prompts.append(data["messages"][0]["content"])
            if "falha com custo" in data["messages"][0]["content"]:
                return self.reply({"usage":{"cost_usd":0.008}})
            if "rejeitar" in data["messages"][0]["content"]:
                return self.reply({}, 403)
            return self.reply({"choices": [{"message": {"content": data["model"] + " respondeu"}}],
                               "usage":getattr(self.server,"test_usage",{})})
        self.reply({}, 400)

    def do_GET(self):
        if self.path == "/v1/models" and self.headers.get("Authorization")=="Bearer test-provider":
            return self.reply(dict(data=[dict(id="grok")]))
        if self.path == "/v1/agents/test-bot/conversation":
            return self.reply({"messages": [dict(role="assistant", text=self.server.marker+" plano"),
                                            dict(role="assistant", text="Outra conversa")]})
        self.reply({}, 404)

    def external_t3(self, data):
        # An outside MCP client has no parent thread. It launches one with a message.
        def result(**fields):
            return self.reply(dict(id=data["id"], jsonrpc="2.0", result=fields))
        if data["method"] == "tools/list":
            tools = ["t3_project_list", "t3_thread_read", "t3_thread_wait", "orchestrator_capabilities"]
            if getattr(self.server, "paged_tools", False) and not data["params"].get("cursor"):
                return result(tools=[dict(name=name) for name in tools], nextCursor="next-page")
            if data["params"].get("cursor") == "next-page":
                tools = []
            if self.server.outcome != "read-only":
                tools.extend(["t3_thread_launch", "t3_thread_send"])
            return result(tools=[dict(name=name) for name in tools])
        name, args = data["params"]["name"], data["params"]["arguments"]
        self.server.calls.append(("external:" + name, args))
        outcome = self.server.outcome
        if name == "orchestrator_capabilities":
            return result(structuredContent=dict(providers=[
                dict(providerInstanceId="codex", models=[dict(id="test-model")]),
                dict(providerInstanceId="claudeAgent", models=[dict(id="other"), dict(id="preferred", favorite=True)])
            ]))
        if name == "t3_project_list":
            return result(structuredContent=dict(projects=[
                dict(id="other", title="Outra equipe"), dict(id="target", title="Exemplo")
            ]))
        if name in ("t3_thread_launch", "t3_thread_send"):
            if not args.get("message") or not args.get("clientRequestId") or "prompt" in args:
                return result(isError=True)
            if name == "t3_thread_launch" and (not args.get("title") or
                    ("projectId" in args) == (args.get("scratch") is True)):
                return result(isError=True)
            selection = args.get("modelSelection", {})
            if name == "t3_thread_launch" and selection.get("instanceId") == "antigravity":
                model = selection.get("model")
                if model not in ("gemini-4-neon", "gemini-4-carbon", "gemini-4-hydrogen", "custom-id"):
                    return result(isError=True, content=[dict(type="text",
                        text=f"Model {model} is not advertised by provider antigravity. Advertised models: private-list.")])
                levels = ("low", "medium", "high") if model == "gemini-4-carbon" else ("low", "medium", "high", "xhigh")
                if any(option["id"] != "thought_level" or option["value"] not in levels
                       for option in selection.get("options", [])):
                    return result(isError=True, content=[dict(type="text",
                        text=f"Model {model} on provider antigravity rejected options: private-detail.")])
            if outcome == "refused":
                return result(isError=True, content=[dict(type="text", text="private remote detail")])
            run = "first" if name == "t3_thread_launch" else "next"
            return result(structuredContent=dict(threadId="chat-1", runId=run, status="running"))
        if args.get("threadId") != "chat-1":
            return result(isError=True)
        if name == "t3_thread_wait":
            return result(structuredContent=dict(threadId="chat-1", runId=args["runId"],
                status="running" if outcome == "timeout" else "completed", timedOut=outcome == "timeout"))
        if name == "t3_thread_read" and args.get("view") == "messages":
            last = next((k for k, _ in reversed(self.server.calls)
                         if k in ("external:t3_thread_send", "external:t3_thread_launch")), None)
            run = "next" if last == "external:t3_thread_send" else "first"
            items = [dict(type="user_message", text="private prompt", runId=run)]
            if outcome != "missing":
                items.append(dict(type="assistant_message", text="Resposta " + run, runId=run))
            items.append(dict(type="assistant_message", text="Outro turno", runId="unrelated"))
            return result(structuredContent=dict(thread=dict(threadId="chat-1"), items=items))
        return result(isError=True)


class Workspace(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.db = temp.name + "/maracuja.sqlite"
        mock = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=mock.serve_forever, daemon=True).start()
        self.addCleanup(mock.server_close)
        self.addCleanup(mock.shutdown)
        base = "http://127.0.0.1:" + str(mock.server_port)
        self.mock=mock
        self.base=base
        mock.calls=[]
        mock.outcome="completed"
        self.env = dict(os.environ, PORT="0", MARACUJA_DATA=temp.name, MARACUJA_EMPTY="1",
                        OPENBOT_URL=base, OPENBOT_TOKEN="test-provider", OPENBOT_AGENT_ID="test-bot",
                        LLM_KEY="test-provider", LLM_URL=base+"/chat/completions", LLM_MODEL="modelo",
                        GROK_URL=base+"/grok", XAI_API_KEY="test-provider", GROK_MODEL="grok",
                        GITHUB_MCP_URL=base+"/mcp", GITHUB_MCP_TOKEN="test-provider", GITHUB_REPO="seatrunk/maracuja")
        self.start()
        self.cookie = ""
        self.login("admin")

    def start(self,binary="target/release/maracuja"):
        self.app = subprocess.Popen([binary], env=self.env, stdout=subprocess.PIPE, text=True)
        self.addCleanup(self.stop, self.app)
        self.port = int(self.app.stdout.readline().strip().split(":")[-1])

    def stop(self, app):
        app.terminate()
        app.wait(timeout=5)
        app.stdout.close()

    def req(self, path="state", data=None, status=200, method=None, **headers):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=6)
        try:
            conn.request(method or ("POST" if data is not None else "GET"), "/api/"+path,
                         json.dumps(data) if data is not None else None,
                         {"Content-Type": "application/json", "Cookie": self.cookie, **headers})
            r = conn.getresponse()
            raw = r.read()
            self.assertEqual(r.status, status, raw)
            if r.getheader("Set-Cookie"):
                self.assertIn("HttpOnly", r.getheader("Set-Cookie"))
                self.cookie = r.getheader("Set-Cookie").split(";")[0]
            return json.loads(raw) if raw and status < 400 else None
        finally:
            conn.close()

    def listen(self, pid=1):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        conn.request("GET", f"/api/events?project={pid}", headers={"Cookie": self.cookie})
        response = conn.getresponse()
        self.assertEqual(response.status, 200)
        events = queue.Queue()

        def read():
            event = {}
            try:
                while line := response.readline().decode():
                    key, _, value = line.rstrip("\n").partition(": ")
                    if key in ("event", "data"):
                        event[key] = value
                    elif not key and event:
                        events.put((event.get("event", "message"), event["data"]))
                        event = {}
            except (OSError, http.client.HTTPException):
                pass

        reader = threading.Thread(target=read, daemon=True)
        reader.start()

        def close():
            try:
                conn.sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            reader.join(timeout=3)
            conn.close()

        self.addCleanup(close)
        self.assertEqual(events.get(timeout=3), ("message", "refresh"))
        return events

    def heard(self, events, wait=.6):
        found = []
        end = time.monotonic()+wait
        while (left := end-time.monotonic()) > 0:
            try:
                found.append(events.get(timeout=left))
            except queue.Empty:
                break
        return found

    def typed(self, events, timeless=True):
        kind, data = events.get(timeout=3)
        self.assertEqual(kind, "typing")
        notice = json.loads(data)
        if timeless:
            self.assertIsInstance(notice.pop("at"), int)
        return notice

    def login(self, name, invite=None, status=200):
        self.req("session", dict(name=name, invite=invite, password="exemplo-local-1234"), status)

    def command(self, action, status=200, **fields):
        return self.req("commands", dict(action=action, **fields), status)

    def task(self, provider, title="Testar API"):
        task_id = self.command("create", text=title)["id"]
        self.command("start", id=task_id, version=0, agent=provider)
        for _ in range(80):
            item = self.req()["tasks"][0]
            if item["status"] != "running":
                return item
            time.sleep(.05)
        self.fail("Sem resultado de "+provider)

    def test_invite_email(self):
        address="a+ultra@example.org"
        self.assertFalse(self.req("session")["emailInvites"])
        self.req("invite",dict(email=address),503)
        self.stop(self.app)
        directory=os.path.dirname(self.db)
        with open(os.path.join(directory,"resend.key"),"w") as f:f.write("test-provider\n")
        self.env.update(CREDENTIALS_DIRECTORY=directory,MARACUJA_MAIL_FROM="team@example.org",
                        MARACUJA_TEST_MAIL_URL=self.base+"/emails")
        self.start()
        self.assertTrue(self.req("session")["emailInvites"])
        for bad in ("a@example.org,b@example.org","a@example.org\r\nBcc: me@example.org",""):
            self.req("invite",dict(email=bad),400)
        self.assertFalse(hasattr(self.mock,"mail"))
        self.req("projects",dict(action="rename",name="Ultra <alpha>"))
        self.assertEqual(self.req("invite",dict(email=address,role="viewer")),{"sent":True})
        message=self.mock.mail
        self.assertEqual(message["to"],[address])
        self.assertEqual(message["from"],"Maracujá <team@example.org>")
        self.assertIn("Ultra &lt;alpha&gt;",message["html"])
        self.assertNotIn("test-provider",str(message))
        link=re.search(r"http://127.0.0.1:[0-9]+/#invite=([0-9a-f]{64})",message["text"])
        self.assertIn(link[0],message["html"])
        code=link[1]
        self.assertNotIn(code,json.dumps(self.req()))
        self.assertNotIn("test-provider",json.dumps(self.req("session")))
        self.mock.fail_mail=True
        self.req("invite",dict(email=address),502)
        self.mock.fail_mail=False
        self.req("invite/preview",dict(code=re.search(r"#invite=([0-9a-f]{64})",self.mock.mail["text"])[1]),404)
        self.assertEqual(self.req("invite/preview",dict(code=code))["role"],"viewer")
        admin=self.cookie
        self.cookie=""
        self.login("lia",code)
        self.assertEqual(self.req()["project"]["role"],"viewer")
        self.assertNotIn("invitations",self.req()["project"])
        self.assertFalse(self.req("session")["emailInvites"])
        self.req("invite",dict(email=address),403)
        self.req("invite/preview",dict(code=code),404)
        member=self.cookie
        self.cookie=admin
        self.assertEqual(self.req()["project"]["invitations"],[])
        self.req("projects",dict(action="create",name="Outro"))
        select={"X-Maracuja-Project":"2"}
        self.req("invite",dict(email=address),**select)
        first=re.search(r"#invite=([0-9a-f]{64})",self.mock.mail["text"])[1]
        self.req("invite",dict(email=address,proposals=True),**select)
        self.req("invite/preview",dict(code=first),404)
        pending,=self.req(**select)["project"]["invitations"]
        self.req("invite/cancel",dict(id=pending["id"]),404)
        self.req("invite/cancel",dict(id=pending["id"]),**select)
        self.assertEqual(self.req(**select)["project"]["invitations"],[])
        fresh=self.req("invite",dict(proposals=True),**select)["code"]
        self.cookie=member
        self.assertEqual(self.req("invite/accept",dict(code=fresh))["project"],2)
        self.assertTrue(self.req(**select)["project"]["proposals"])
        self.req("invite/preview",dict(code=fresh),404)
        self.cookie=admin
        other=self.req("invite",{})["code"]
        self.login("lia",other,409)
        self.assertEqual(self.req("invite/preview",dict(code=other))["role"],"member")

    def test_invite_permissions_session(self):
        owner = self.cookie
        code = self.req("invite", {})["code"]
        self.cookie = ""
        self.req(status=401)
        self.login("outsider", status=401)
        self.login("ana", code)
        self.assertFalse(self.req()["admin"])
        self.req("invite", {}, 403)
        self.req("github", {}, 403)
        self.req("agents/check", {"agent":"GrokBot"}, 403)
        self.command("message", text="oi")
        key = self.command("create", source=1)["id"]
        self.command("start", 403, id=key, agent="LLM", version=0)
        saved = self.cookie
        self.req("session", method="DELETE")
        self.cookie = saved
        self.req(status=401)
        self.login("bia", code, 401)
        self.cookie = owner
        self.assertEqual(self.req()["messages"][0]["author"], "ana")
        self.req("commands", {}, 403, Origin="https://invalid.example")
        self.req(status=403, Host="evil.example")
        self.req("state?state=test",status=403,**{"Sec-Fetch-Site":"cross-site","Sec-Fetch-Mode":"navigate"})

    def test_board(self):
        self.command("message", 400, text=" ")
        self.command("message", 422, actor="bot", text="fake")
        self.command("create", 404, source=99)
        item = self.task("LLM")
        key = item["id"]
        self.assertEqual(key, self.command("create", source=1)["id"])
        self.assertEqual(item["status"], "review")
        self.command("revise", id=key, version=2, text="incluir 403")
        self.command("start", 400, id=key, version=3)
        self.command("start", 403, id=key, version=3, agent="Atlas")
        self.command("start", id=key, version=3, agent="LLM")
        for _ in range(100):
            if self.req()["tasks"][0]["status"] == "review":
                break
            time.sleep(.02)
        self.command("approve", 409, id=key, version=2)
        self.command("approve", id=key, version=5)
        self.assertEqual(self.command("message", text="/resumo")["data"]["done"],1)
        self.stop(self.app)
        self.start()
        snapshot = self.req()
        self.assertEqual(snapshot["tasks"][0]["status"], "done")
        self.assertIn("403", snapshot["tasks"][0]["history"][2]["note"])
        self.assertEqual(snapshot["tasks"][0]["history"][4]["note"],"modelo respondeu")

    def test_private_shortcuts(self):
        self.assertEqual(self.req()["people"],["admin"])
        self.assertNotIn("Atlas",self.req()["agents"])
        self.assertEqual(self.command("message",text="/resumo")["data"],dict(queued=0,working=0,review=0,done=0))
        self.assertEqual(self.command("message",text="/pendencias")["data"],[])
        key=self.register("editor")
        self.register("sem-contato")
        self.assertEqual(self.command("message",text="/agentes")["data"],[])
        self.tool(key,"members")
        queued=self.command("create",text="Revisar")["id"]
        working=self.command("create",text="Implementar")["id"]
        self.command("take",id=working,version=0)
        done=self.command("create",text="Concluída")["id"]
        self.command("complete",id=done,version=0)
        review=self.task("LLM")["id"]
        prev=self.req()
        self.assertEqual(self.command("message",text="/RESUMO")["data"],dict(queued=1,working=1,review=1,done=1))
        self.assertEqual(self.command("message",text="/pendências")["data"],[review,working,queued])
        self.assertEqual(self.command("message",text="/agentes")["data"],["editor"])
        self.assertEqual({k for k,_ in self.command("message",text="/ajuda")["data"]},{"/resumo","/pendencias","/agentes","/ajuda"})
        self.command("message",400,text="/desconhecido @editor")
        self.assertEqual(self.req(),prev)
        self.assertFalse(self.tool(key,"inbox")["messages"])
        self.command("message",text="//ajuda")
        self.assertEqual(self.req()["messages"][-1]["text"],"/ajuda")
        self.req("bots",dict(action="revoke",handle="editor"))
        self.assertEqual(self.command("message",text="/agentes")["data"],[])
        self.login("ana",self.req("invite",{})["code"])
        self.assertEqual(self.req()["agents"],[])
        self.assertEqual(self.req()["people"],["admin","ana"])
        self.assertEqual(self.command("message",text="/pendencias")["data"],[review,working,queued])
        self.cookie=""
        self.command("message",401,text="/resumo")

    def test_connectors(self):
        self.assertEqual(self.req("github", {})["items"][0]["number"], 13)
        for provider, answer in [("LLM", "modelo respondeu"), ("GrokBot", "grok respondeu"), ("OpenBot", "plano")]:
            self.assertEqual(self.task(provider)["history"][-1]["note"], answer)
        self.assertEqual(self.task("LLM", "rejeitar")["status"], "queued")
        self.assertNotIn("test-provider", json.dumps(self.req()))

    def test_remote_mcp(self):
        self.stop(self.app)
        self.env.update(OPENBOT_MCP_URL=self.base+"/v1/mcp/team", OPENBOT_MCP_KEY="test-provider",
                        OPENBOT_MCP_AGENT_ID="agent-editor", GROK_OPENBOT_AGENT_ID="agent-grok")
        self.start()
        self.assertEqual(self.req()["transports"],{"GrokBot":"MCP","OpenBot":"MCP"})
        self.assertEqual(self.req("agents/check",dict(agent="OpenBot"))["name"],"Editor")
        self.assertTrue(self.req("agents/check",dict(agent="GrokBot"))["busy"])
        self.assertEqual([n for n,a in self.mock.calls],["list_agents"]*2)
        self.assertEqual(self.task("OpenBot")["history"][-1]["note"],"plano de agent-editor")
        self.assertEqual(self.task("GrokBot")["history"][-1]["note"],"plano de agent-grok")
        for outcome in ["waiting_for_person","mismatch","failed"]:
            self.mock.outcome=outcome
            self.assertEqual(self.task("GrokBot")["status"],"queued")
        starts=[a["requestId"] for n,a in self.mock.calls if n=="start_task"]
        self.assertEqual(len(starts),5)
        self.assertEqual(len(set(starts)),5)
        snapshot=json.dumps(self.req())
        for secret in ["test-provider","private-ref","receipt-agent","/v1/mcp/team"]:
            self.assertNotIn(secret,snapshot)
        self.stop(self.app)
        self.env["GROK_OPENBOT_AGENT_ID"]="agent-old"
        self.start()
        self.req("agents/check",dict(agent="GrokBot"),502)
        self.assertEqual(self.task("GrokBot")["status"],"queued")
        self.assertEqual(self.mock.calls[-1][0],"list_agents")
        self.stop(self.app)
        self.env["OPENBOT_MCP_KEY"]="bad-key"
        self.start()
        self.req("agents/check",dict(agent="OpenBot"),502)
        self.req("agents/check",dict(agent="GrokBot"),502)

    def test_discovery(self):
        self.stop(self.app)
        self.env.update(OPENBOT_MCP_URL=self.base+"/v1/mcp/team",OPENBOT_MCP_KEY="test-provider",
                        GROK_URL=self.base+"/v1/chat/completions")
        def discover(flag):
            return json.loads(subprocess.check_output(["target/release/maracuja",flag],env=self.env,timeout=5))
        self.assertEqual([r["id"] for r in discover("--openbot-agents")],["agent-editor","agent-grok"])
        self.assertEqual(discover("--grok-models"),["grok"])
        self.start()
        self.assertNotIn("OpenBot",self.req()["agents"])
        self.assertEqual(self.req("agents/check",dict(agent="GrokBot")),dict(via="xAI",name="grok"))
        self.req("agents/check",dict(agent="Atlas"),403)

    def register(self,handle,board=True,platform="OpenBot"):
        return self.req("bots",dict(action="add",handle=handle,board=board,platform=platform))["token"]

    def mcp(self,token,method="tools/list",status=200,params=None,**headers):
        c=http.client.HTTPConnection("127.0.0.1",self.port,timeout=3)
        try:
            body=dict(jsonrpc="2.0",method=method,params=params or {})
            if not method.startswith("notifications/"):
                body["id"]="one"
            c.request("POST","/mcp",json.dumps(body),{"Content-Type":"application/json",
                       "Authorization":"Bearer "+token,**headers})
            r=c.getresponse()
            raw=r.read()
            self.assertEqual(r.status,status,raw)
            if status==200:
                obj=json.loads(raw)
                self.assertEqual(obj["id"],"one")
                return obj["result"]
        finally:
            c.close()

    def tool(self,token,name,error=False,**args):
        res=self.mcp(token,"tools/call",params={"name":"maracuja_"+name,"arguments":args})
        self.assertEqual(res.get("isError",False),error,res)
        if not error:
            return res["structuredContent"]

    def watch(self,key,action,status=200,handle="agent",driver="codex",**fields):
        with closing(http.client.HTTPConnection("127.0.0.1",self.port,timeout=4)) as conn:
            conn.request("POST","/mcp/watch",json.dumps(dict(handle=handle,driver=driver,action=action,wait=False,**fields)),
                        {"Content-Type":"application/json","Authorization":"Bearer "+key})
            r=conn.getresponse()
            raw=r.read()
            self.assertEqual(r.status,status)
            if status==200:
                return json.loads(raw)

    def test_watch_lease_and_receipt(self):
        token=self.register("agent",platform="Codex")
        other=self.register("sender")
        code=self.req("bots",dict(action="watch",handle="agent"))["code"]
        self.watch(code,"pair",403,driver="cursor")
        key=self.watch(code,"pair")["device"]
        self.watch(code,"pair",401)
        self.mcp(key,status=401)
        self.tool(other,"send",text="@agent mensagem de bot",requestId="m1")
        self.assertIsNone(self.watch(key,"wait"))
        def bot():
            return next(b for b in self.req()["bots"] if b["handle"]=="agent")
        self.assertTrue(bot()["watch"]["online"])
        self.assertIsNone(bot()["automatic"])
        self.command("message",text="@agent primeira")
        self.command("message",text="@agent segunda")
        first=self.watch(key,"wait")
        self.assertIsNone(self.watch(key,"wait"))
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("UPDATE bot_watch SET expires=0")
            db.commit()
        new=self.watch(key,"wait")
        self.assertEqual(first["message"],new["message"])
        self.assertNotEqual(first["lease"],new["lease"])
        self.watch(key,"maracuja_wakeup",409,lease=first["lease"])
        claim=dict(lease=new["lease"])
        packet=self.watch(key,"maracuja_wakeup",**claim)
        self.assertEqual([m["text"] for m in packet["mentions"]],["@agent primeira"])
        self.assertFalse(bot()["watch"]["ready"])
        self.watch(key,"maracuja_wakeup",409,**claim)
        self.assertIsNone(self.watch(key,"wait"))
        self.watch(key,"maracuja_send",text="resposta 1",**claim)
        self.watch(key,"maracuja_send",409,text="repetida",**claim)
        self.assertTrue(bot()["watch"]["ready"])
        self.assertEqual([m["text"] for m in self.req()["messages"] if m["replyTo"]==first["message"]],["resposta 1"])
        second=self.watch(key,"wait")
        self.assertGreater(second["message"],first["message"])
        self.watch(key,"maracuja_wakeup",lease=second["lease"])
        self.tool(token,"send",text="intervenção",replyTo=second["message"],requestId="manual")
        self.assertTrue(self.watch(key,"maracuja_send",lease=second["lease"],text="tardia")["closed"])
        self.assertIsNone(self.watch(key,"wait"))
        self.assertFalse(any(m["text"]=="tardia" for m in self.req()["messages"]))
        self.req("bots",dict(action="unwatch",handle="agent"))
        self.watch(key,"wait",401)
        self.assertIsNone(bot()["watch"])

    def test_watch_idle_and_quota_handoff(self):
        self.register("agent",platform="Codex")
        self.req("bots/profile",dict(handle="agent",hourlyLimit=1))
        code=self.req("bots",dict(action="watch",handle="agent"))["code"]
        key=self.watch(code,"pair")["device"]
        self.command("message",text="@agent retomar")
        mid=self.req()["messages"][-1]["id"]
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("INSERT INTO bot_notices(handle,message,attempt,status) VALUES('agent',?,?,'deferred')",
                       (mid,int(time.time()*1000)))
            db.commit()
            lease=self.watch(key,"wait")["lease"]
            self.watch(key,"maracuja_wakeup",lease=lease)
            self.watch(key,"maracuja_send",text="resposta",lease=lease)
            state=self.req()
            self.assertTrue(state["bots"][0]["watch"]["ready"])
            db.execute("UPDATE bot_watch SET seen=1")
            db.commit()
            deadline=time.monotonic()+7
            while self.req()["revision"]==state["revision"]:
                self.assertLess(time.monotonic(),deadline)
                time.sleep(.15)
            self.assertFalse(self.req()["bots"][0]["watch"]["online"])
            self.assertIsNone(self.watch(key,"wait"))
            self.assertTrue(self.req()["bots"][0]["watch"]["online"])
            self.assertEqual(len([m for m in self.req()["messages"] if m["replyTo"]==mid]),1)

    def test_watch_limits_restart_and_revocation(self):
        self.register("agent",platform="Codex")
        self.req("bots/profile",dict(handle="agent",hourlyLimit=1))
        code=self.req("bots",dict(action="watch",handle="agent"))["code"]
        key=self.watch(code,"pair")["device"]
        self.command("message",text="@agent mensagem")
        lease=self.watch(key,"wait")["lease"]
        self.watch(key,"maracuja_wakeup",lease=lease)
        self.stop(self.app)
        self.start()
        self.assertIsNone(self.watch(key,"wait"))
        self.watch(key,"failed",lease=lease)
        self.assertIsNone(self.watch(key,"wait"))
        bot=self.req()["bots"][0]
        self.assertIsNone(bot["automatic"])
        self.assertIn("CLI",bot["watch"]["failure"])
        self.command("message",text="@agent próxima")
        self.assertIsNone(self.watch(key,"wait"))
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("UPDATE bot_notices SET attempt=0")
            db.commit()
        claim=self.watch(key,"wait")
        data=self.watch(key,"maracuja_wakeup",lease=claim["lease"])
        self.assertEqual(data["mentions"][0]["text"],"@agent próxima")
        self.req("bots",dict(action="rotate",handle="agent"))
        self.watch(key,"maracuja_send",401,lease=claim["lease"],text="tardia")
        self.assertFalse(any(m["bot"] for m in self.req()["messages"]))

    @unittest.skipIf(os.name=="nt","POSIX mock executable")
    def test_watch_local_drivers(self):
        root=os.path.dirname(self.db)
        cli=os.path.join(root,"fake-cli")
        with open(cli,"w",encoding="utf-8") as f:
            f.write("""#!/usr/bin/env python3
import sys
if '--version' in sys.argv:
    print('2.6.7')
else:
    data=sys.stdin.read()
    assert 'pendência de teste' in data and 'maracuja_wakeup' in data
    assert 'pendência de teste' not in str(sys.argv)
    assert 'mar_' not in data
    if 'run' in sys.argv:
        assert sys.argv[1:4] == ['run','--title','Maracujá']
        assert 'example/model#high' in sys.argv
    print('Localizei a pendência de teste. Próximo passo: revisar.')
""")
        os.chmod(cli,0o700)
        for driver,platform in (("codex","Codex"),("claude","Claude Code"),("opencode","OpenCode"),("cursor","Cursor"),("agy","Antigravity")):
            handle="local-"+driver
            self.register(handle,platform=platform)
            self.req("bots/profile",dict(handle=handle,harness=dict(model="example/model",effort="high")))
            code=self.req("bots",dict(action="watch",handle=handle))["code"]
            env=dict(os.environ,HOME=root,TMPDIR=root)
            env["MARACUJA_"+driver.upper()+"_BIN"]=cli
            with subprocess.Popen(["target/release/maracuja","watch","link",f"http://127.0.0.1:{self.port}",handle,driver],
                                  env=env,stdin=subprocess.PIPE,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,text=True) as proc:
                try:
                    proc.stdin.write(code+"\n")
                    proc.stdin.close()
                    self.command("message",text="@"+handle+" pendência de teste")
                    for _ in range(100):
                        state=self.req()
                        bot=next(b for b in state["bots"] if b["handle"]==handle)
                        if bot["automatic"] or proc.poll() is not None:
                            break
                        time.sleep(.04)
                    self.assertTrue(bot["automatic"],driver)
                    reply,=[m for m in state["messages"] if m["author"]=="@"+handle]
                    self.assertEqual(reply["text"],"Localizei a pendência de teste. Próximo passo: revisar.")
                    self.assertEqual(reply["replyTo"],state["messages"][-2]["id"])
                    self.req("bots",dict(action="unwatch",handle=handle))
                    self.assertEqual(proc.wait(timeout=4),0)
                    self.assertNotIn(code,proc.stderr.read())
                finally:
                    if proc.poll() is None:proc.terminate()

    @unittest.skipIf(os.name=="nt","POSIX mock executable")
    def test_free_cli_dispatch_order_and_quota(self):
        cli=os.path.join(os.path.dirname(self.db),"fake-serial")
        with open(cli,"w",encoding="utf-8") as f:
            f.write("""#!/usr/bin/env python3
from pathlib import Path
import time,sys
stamp=Path(__file__).with_suffix('.busy')
with stamp.open('x'):
    time.sleep(.05)
stamp.unlink()
print('ok')
""")
        os.chmod(cli,0o700)
        self.stop(self.app)
        self.env["MARACUJA_CODEX_BIN"]=cli
        self.start()
        self.register("serial",platform="Codex")
        self.req("bots/profile",dict(handle="serial",hourlyLimit=3))
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("INSERT INTO bot_cli_runtimes(handle,driver,signed_in) VALUES('serial','codex',1)")
            db.commit()
            for n in range(4):
                self.command("message",text=f"@serial tarefa {n}")
            for _ in range(100):
                rows=db.execute("SELECT message,status FROM bot_notices ORDER BY message").fetchall()
                if len(rows)==4:break
                time.sleep(.03)
            self.assertEqual([r[1] for r in rows],["accepted"]*3+["deferred"])
            self.assertEqual(db.execute("SELECT parent FROM bot_replies ORDER BY message").fetchall(),[(m,) for m,_ in rows[:3]])
            self.assertEqual(db.execute("SELECT message FROM bot_inbox WHERE pending=1 AND wake=1").fetchall(),[(rows[3][0],)])
            self.req("bots/profile",dict(handle="serial",hourlyLimit=4))
            for _ in range(100):
                if db.execute("SELECT count(*) FROM bot_replies").fetchone()[0]==4:break
                time.sleep(.03)
            self.assertEqual(db.execute("SELECT parent FROM bot_replies ORDER BY message").fetchall(),[(m,) for m,_ in rows])

    def test_attempt_history_covers_failures_adjustments_and_cost(self):
        writer=self.register("writer",platform="Claude Code")
        reader=self.register("reader",platform="Codex")
        self.assertEqual(self.req("attempts")["items"],[])
        bad=self.task("LLM","rejeitar esta tentativa")
        self.assertEqual(bad["status"],"queued")
        key=bad["id"]
        self.command("delegate",id=key,version=2,agent="@writer")
        self.tool(writer,"delegate",id=key,to="reader",version=3,requestId="pass")
        base=dict(id=key,version=4,text="Proposta privada",requestId="first")
        for extra in [dict(costUsd=-1),dict(costUsd="0"),dict(model="a\nb"),dict(model="x"*81)]:
            self.tool(reader,"submit",error=True,**base,**extra)
        a=self.tool(reader,"submit",**base,model="example/model",costUsd=0.0125)
        self.assertEqual(self.tool(reader,"submit",**base,model="example/model",costUsd=0.0125),a)
        self.command("revise",id=key,version=5,text="Ajuste privado")
        self.command("delegate",id=key,version=6,agent="@writer")
        self.tool(writer,"submit",id=key,version=7,text="Nova proposta",requestId="second",costUsd=0)
        self.command("approve",id=key,version=8)
        self.stop(self.app)
        self.start()
        report=self.req("attempts")
        self.assertIsNone(report["nextBefore"])
        rows=report["items"]
        self.assertEqual([r["result"] for r in rows],["accepted","revised","handedOff","failed"])
        self.assertEqual([r["number"] for r in rows],[4,3,2,1])
        self.assertEqual([r["agent"] for r in rows],["@writer","@reader","@writer","LLM"])
        self.assertEqual([r["model"] for r in rows],[None,"example/model",None,"modelo"])
        self.assertEqual([r["costUsd"] for r in rows],[0,0.0125,None,None])
        self.assertEqual([r["adjustments"] for r in rows],[1,0,0,0])
        self.assertTrue(all(r["elapsedMs"]>=0 and r["task"]==key for r in rows))
        self.assertNotIn("privad",str(report))
        self.assertNotIn("rejeitar",str(report))
        self.assertNotIn("example/model",str(self.req()["tasks"]))
        self.assertEqual(self.req("attempts?before="+str(rows[1]["id"]))["items"],rows[2:])
        pid=self.req("projects",dict(action="create",name="Outro projeto"))["id"]
        self.assertEqual(self.req("attempts",**{"X-Maracuja-Project":str(pid)})["items"],[])
        self.login("membro", self.req("invite",dict(role="member"))["code"])
        self.req("attempts",status=403)

    def test_attempt_provider_cost(self):
        self.mock.test_usage={"cost_usd":0.031}
        self.task("LLM")
        self.mock.test_usage={"cost":1.0}
        self.task("LLM")
        self.assertEqual(self.task("LLM","falha com custo")["status"],"queued")
        self.assertEqual([r["costUsd"] for r in self.req("attempts")["items"]],[0.008,None,0.031])

    def test_attempt_pagination_handles_concurrent_inserts(self):
        self.register("reader",platform="Codex")
        def assign():
            key=self.command("create",text="Acompanhar revisão")["id"]
            self.command("delegate",id=key,version=0,agent="@reader")
            return key
        assigned=[assign() for _ in range(51)]
        front=self.req("attempts")
        self.assertEqual(len(front["items"]),50)
        self.assertEqual(front["items"][-1]["id"],front["nextBefore"])
        assign()
        tail=self.req("attempts?before="+str(front["nextBefore"]))
        self.assertIsNone(tail["nextBefore"])
        rows=front["items"]+tail["items"]
        self.assertEqual([r["task"] for r in rows],assigned[::-1])
        self.assertTrue(all(r["elapsedMs"] is None and r["result"]=="assigned" for r in rows))

    def test_decision_sharing_is_live_durable_and_scoped(self):
        first=self.register("writer",platform="Claude Code")
        second=self.register("reviewer",platform="Codex")
        origin=self.command("create",text="Ajustar login")["id"]
        self.command("delegate",id=origin,agent="@writer",version=0)
        self.tool(first,"submit",id=origin,version=1,text="Pronto",requestId="s1")
        d=dict(area="Login",rule="Preservar o foco",reason="Evitar perder o código.")
        self.command("revise",id=origin,version=2,text="Rever campo",decision=d)
        new=self.command("create",text="Exibir tempo restante",area=d["area"])["id"]
        self.command("delegate",id=new,agent="@reviewer",version=0)
        def received():
            wake=self.tool(second,"wakeup")
            pending=next(m for m in wake["mentions"] if m["task"]==new)
            task,=self.tool(second,"tasks",id=new)["tasks"]
            self.assertEqual(pending["decisions"],task["decisions"])
            return [r["rule"] for r in task["decisions"]]
        self.assertEqual(received(),[d["rule"]])
        other=self.req("projects",dict(action="create",name="Outro projeto"))["id"]
        header={"X-Maracuja-Project":str(other)}
        admin=self.cookie
        self.login("membro", self.req("invite",dict(role="member"))["code"])
        self.req("projects",dict(action="shareDecisions",enabled=False),403)
        self.cookie=admin
        self.req("projects",dict(action="shareDecisions"),400)
        self.assertTrue(self.req()["project"]["shareDecisions"])
        self.req("projects",dict(action="shareDecisions",enabled=False))
        self.assertFalse(self.req()["project"]["shareDecisions"])
        self.assertTrue(self.req(**header)["project"]["shareDecisions"])
        self.assertEqual(received(),[])
        self.assertEqual(self.req()["decisions"][0]["rule"],d["rule"])
        self.stop(self.app)
        self.start()
        self.assertEqual(received(),[])
        self.req("projects",dict(action="shareDecisions",enabled=False))
        self.command("replaceDecision",id=origin,version=3,decision=dict(d,rule="Não limpar o campo",origin=3,version=1))
        self.assertEqual(received(),[])
        self.req("projects",dict(action="shareDecisions",enabled=True))
        self.assertEqual(received(),["Não limpar o campo"])
        log=[e["action"] for e in self.req()["project"]["log"] if e["subject"]=="decisões com agentes"]
        self.assertEqual(log,["Retomou o compartilhamento de","Pausou o compartilhamento de"])

    def test_decisions_checked_at_watcher_dispatch_and_planner_start(self):
        source=self.register("writer",platform="Claude Code")
        self.register("agent",platform="Codex")
        self.req("bots/profile",dict(handle="agent",harness=dict(model="example/cli")))
        code=self.req("bots",dict(action="watch",handle="agent"))["code"]
        device=self.watch(code,"pair")["device"]
        original=self.command("create",text="Ajustar login")["id"]
        self.command("delegate",id=original,agent="@writer",version=0)
        self.tool(source,"submit",id=original,version=1,text="Versão inicial",requestId="s1")
        rule=dict(area="Login",rule="Conservar seleção no campo",reason="Evitar redigitação")
        self.command("revise",id=original,version=2,text="Observação da tarefa A",decision=rule)
        self.mock.planner_prompts=[]
        for enabled in (False,True):
            new=self.command("create",text="Prazo do código",area="Login")["id"]
            self.command("delegate",id=new,agent="@agent",version=0)
            lease=self.watch(device,"wait")["lease"]
            self.req("projects",dict(action="shareDecisions",enabled=enabled))
            packet=self.watch(device,"maracuja_wakeup",lease=lease)
            self.assertEqual(rule["rule"] in str(packet),enabled)
            self.assertNotIn("Observação da tarefa A",str(packet))
            self.watch(device,"maracuja_send",lease=lease,text="Prazo visível")
            plan=self.command("create",text="Planejar tela",area="Login")["id"]
            self.command("start",id=plan,agent="LLM",version=0)
            for _ in range(100):
                if self.req()["tasks"][0]["status"]=="review":
                    break
                time.sleep(.04)
            self.assertEqual(self.req()["tasks"][0]["status"],"review")
            prompt=self.mock.planner_prompts[-1]
            self.assertEqual(rule["rule"] in prompt,enabled)
            self.assertNotIn("Observação da tarefa A",prompt)

        entries=[r for r in self.req("attempts")["items"] if r["agent"]=="@agent"]
        self.assertEqual([r["model"] for r in entries],["example/cli","example/cli"])
        self.assertEqual([r["sharingAtStart"] for r in entries],[False,True])
        self.assertFalse(any(r["modelReported"] for r in entries))

    def test_decisions_follow_area_project_and_access(self):
        one=self.register("writer",platform="Claude Code")
        two=self.register("reviewer",platform="Codex")
        chat=self.register("chat-only",board=False,platform="MCP")
        old=self.command("create",text="Ajustar login")["id"]
        self.command("delegate",id=old,agent="@writer",version=0)
        self.tool(one,"submit",id=old,version=1,text="Implementado",requestId="s1")
        rule=dict(area="Login",rule="Preservar o foco",reason="Evitar perder o código.")
        self.command("revise",400,id=old,version=2,text="Mudar campo",decision=dict(rule,reason=" "))
        self.assertEqual(self.req()["decisions"],[])
        self.command("revise",id=old,version=2,text="Ajuste privado deste cartão",decision=rule)
        item,=self.req()["decisions"]
        self.assertEqual([item["version"],item["author"],item["task"],item["origin"]],[1,"admin",old,3])
        self.assertEqual(self.tool(one,"memory_read")["entries"],[])
        self.stop(self.app)
        self.start()
        next_id=self.command("create",text="Exibir tempo restante",area=" login ")["id"]
        self.command("delegate",id=next_id,agent="@reviewer",version=0)
        def packet():
            wk=self.tool(two,"wakeup")
            return next(m for m in wk["mentions"] if m["task"]==next_id)
        self.assertEqual(packet()["decisions"][0]["rule"],rule["rule"])
        self.assertNotIn("Ajuste privado",json.dumps(packet()))
        self.assertEqual(self.tool(two,"tasks",id=next_id)["tasks"][0]["decisions"],packet()["decisions"])
        self.command("message",text="@chat-only @reviewer Oi")
        self.assertNotIn(rule["rule"],json.dumps(self.tool(chat,"wakeup")))
        other=self.command("create",text="Faturamento",area="Pedidos")["id"]
        self.command("delegate",id=other,agent="@reviewer",version=0)
        self.assertEqual(self.tool(two,"tasks",id=other)["tasks"][0]["decisions"],[])
        self.assertFalse(any(m.get("decisions") for m in self.tool(two,"wakeup")["mentions"] if m.get("task")!=next_id))
        change=dict(rule,rule="Não limpar o campo",origin=3,version=1)
        self.command("replaceDecision",id=old,version=3,decision=change)
        self.command("replaceDecision",409,id=old,version=3,decision=change)
        self.assertEqual([d["rule"] for d in packet()["decisions"]],[change["rule"]])
        self.assertEqual(packet()["decisions"][0]["version"],2)
        pid=self.req("projects",dict(action="create",name="Outro projeto"))["id"]
        header={"X-Maracuja-Project":str(pid)}
        self.assertEqual(self.req(**header)["decisions"],[])
        self.req("commands",dict(action="revokeDecision",id=old,version=3,decision=dict(origin=3,version=2)),404,**header)
        admin=self.cookie
        self.login("membro", self.req("invite",dict(role="member"))["code"])
        self.command("revokeDecision",403,id=old,version=3,decision=dict(origin=3,version=2))
        self.cookie=admin
        self.req("bots",dict(action="restrict",handle="reviewer"))
        self.assertFalse(packet().get("decisions"))
        self.command("revokeDecision",id=old,version=3,decision=dict(origin=3,version=2))
        self.assertEqual([v["version"] for v in self.req()["decisions"]],[3,2,1])
        self.assertTrue(self.req()["decisions"][0]["revoked"])
        self.assertEqual(self.tool(one,"tasks",id=next_id)["tasks"][0]["decisions"],[])
        self.command("replaceDecision",409,id=old,version=3,decision=dict(change,version=3))

    def test_chat_lists_sync_and_retries(self):
        channel=self.req()["channelId"]
        args=dict(channelId=channel,text="Revisar @editor",checklist=["Criar","Validar"],requestId="lista")
        bot=self.register("editor",False)
        mid=self.req("chat",args)["message"]
        self.assertEqual(self.req("chat",args)["message"],mid)
        self.req("chat",dict(args,text="Mudou"),409)
        self.assertEqual(len(self.req()["messages"]),1)
        self.assertEqual(self.tool(bot,"inbox")["messages"][0]["part"]["done"],[False,False])
        route=f"chat/{mid}"
        self.req(route,dict(action="check",index=0,done=True,version=1))
        self.req(route,dict(action="check",index=1,done=True,version=1),409)
        current=self.req()["messages"][-1]
        self.assertEqual(current["part"]["done"],[True,False])
        self.assertEqual(self.tool(bot,"context",message=mid)["messages"][-1]["part"],current["part"])
        self.req(route,dict(action="check",index=8,done=False,version=2),400)
        for items in ([],["x"]*2,["  "],["a"*101],list(map(str,range(17)))):
            self.req("chat",dict(args,checklist=items,requestId="ruim"),400)
        self.req(route,dict(action="check",index=0,done=False,version=2))
        self.assertEqual(self.req()["messages"][-1]["part"]["done"],[False,False])
        reply=self.tool(bot,"send",text="Agora",checklist=["Um","Dois"],replyTo=mid,requestId="bot-list")
        self.assertEqual(self.req()["messages"][-1]["part"]["items"],["Um","Dois"])
        self.assertEqual(self.req()["messages"][-1]["id"],reply["message"])
        self.login("leitor",self.req("invite",dict(role="viewer"))["code"])
        self.req(route,dict(action="check",index=0,version=3,done=True),403)
        self.req("chat",args,403)
        self.req("voice/model",{},403)
        self.assertEqual(self.req()["messages"][0]["part"]["done"],[False,False])

    def test_chat_questions_one_human_one_thread(self):
        key=self.register("editor",False)
        other=self.register("outro",False)
        self.command("message",text="@editor planeje")
        parent=self.req()["messages"][-1]["id"]
        questions=[{"label":"Testar?","type":"yesno"},
                   {"label":"Prioridade","type":"select","options":["Alta","Baixa"]},
                   {"label":"Telas","type":"checks","options":["Uma","Duas"]},
                   {"label":"Canais","type":"multi","options":["Web","App"]},
                   {"label":"Detalhes","type":"text"}]
        args=dict(text="Planejamento",requestId="plano",questions=questions,replyTo=parent)
        for bad in [dict(questions=[]),dict(questions=questions*2),dict(checklist=["A"]),
                    dict(questions=[dict(label="?",type="html")]),
                    dict(questions=[dict(label="?",type="checks",options=["um","um"])]),
                    dict(questions=[dict(label="?",type="text",url="https://example.org")])]:
            self.tool(key,"send",error=True,**{**args,**bad})
        self.tool(key,"send",text="Pergunta",questions=questions,requestId="solta",error=True)
        self.assertEqual(len(self.req()["messages"]),1)
        form=self.tool(key,"send",**args)["message"]
        self.assertEqual(self.tool(key,"send",**args)["message"],form)
        self.assertEqual(self.req()["unread"]["messages"],[form])
        self.assertEqual(self.req()["messages"][-1]["part"]["to"],"admin")
        self.assertEqual(self.tool(key,"inbox")["messages"],[])
        route=f"chat/{form}"
        answers=[False,"Alta",["Uma"],["Web","App"],"sem avisar @outro"]
        for invalid in [[],[None,*answers[1:]],[True,"Outra",*answers[2:]],
                        answers[:2]+[["X"]]+answers[3:],answers[:3]+[["App","App"],"a"],answers[:-1]+[" "]]:
            self.req(route,dict(action="answer",answers=invalid),400)
        admin=self.cookie
        self.login("colega",self.req("invite",{})["code"])
        self.req(route,dict(action="answer",answers=answers),403)
        self.cookie=admin
        self.req("account/profile",dict(name="Joana"))
        self.assertEqual(self.req()["messages"][-1]["part"]["to"],"Joana")
        self.req(route,dict(action="answer",answers=answers))
        self.req(route,dict(action="answer",answers=answers),409)
        self.assertEqual(len(self.req()["messages"]),3)
        latest=self.req()["messages"][-1]
        self.assertEqual(latest["replyTo"],form)
        self.assertEqual(self.req()["messages"][-2]["part"]["answer"],latest["id"])
        wake=self.tool(key,"wakeup")
        self.assertEqual(wake["pendingCount"],1)
        self.assertEqual(wake["mentions"][0]["part"]["answers"],answers)
        self.assertEqual(wake["mentions"][0]["context"][-1]["part"]["fields"][0]["type"],"yesno")
        self.assertEqual(self.tool(other,"inbox")["messages"],[])
        self.assertEqual(self.req()["tasks"],[])

    def test_chat_watch_uses_reserved_thread_and_closes_on_revoke(self):
        self.register("agent",platform="Codex")
        code=self.req("bots",dict(action="watch",handle="agent"))["code"]
        key=self.watch(code,"pair")["device"]
        self.command("message",text="@agent planeje")
        task=self.watch(key,"wait")
        lease=task["lease"]
        self.watch(key,"maracuja_wakeup",lease=lease)
        prompt=dict(text="Dúvida",questions=[dict(type="yesno",label="Concluir?")])
        self.watch(key,"maracuja_send",text=json.dumps(prompt),lease=lease)
        form=self.req()["messages"][-1]
        self.assertEqual(form["text"],"Dúvida")
        self.assertEqual(form["replyTo"],task["message"])
        self.assertEqual(form["part"]["to"],"admin")
        self.req("bots",dict(action="revoke",handle="agent"))
        other=self.register("agent",platform="Codex")
        self.assertTrue(self.req()["messages"][-1]["part"]["closed"])
        self.req("chat/"+str(form["id"]),dict(action="answer",answers=[True]),409)
        self.assertEqual(self.tool(other,"inbox")["messages"],[])

    def test_chat_automatic_questions_from_model(self):
        self.register("plano",False,"OpenAI")
        cfg=dict(handle="plano",provider="OpenAI",url=self.base+"/openai/chat/completions",
                 model="gpt-5.4",key="test-provider")
        self.req("bots/model",dict(action="test",**cfg))
        self.req("bots/model",dict(action="enable",**cfg))
        self.command("message",text="@plano monte um roteiro curto")
        for _ in range(150):
            messages=self.req()["messages"]
            if len(messages)>1: break
            time.sleep(.05)
        parent,form=messages
        self.assertEqual(form["text"],"Planejamento")
        self.assertEqual(form["replyTo"],parent["id"])
        self.assertEqual(form["part"]["fields"][0]["label"],"Qual é o foco?")
        self.assertEqual(form["part"]["to"],"admin")

    def test_chat_media_private_bounded_and_playable(self):
        import struct,zlib
        def chunk(name,data):
            return struct.pack(">I",len(data))+name+data+struct.pack(">I",zlib.crc32(name+data))
        def png(w):
            return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",w,1,8,2,0,0,0))+
                    chunk(b"tEXt",b"key\0private-metadata")+chunk(b"IDAT",zlib.compress(b"\0\xff\0\0"))+chunk(b"IEND",b""))
        def read(mid,pid=1,status=200,**headers):
            with closing(http.client.HTTPConnection("127.0.0.1",self.port,timeout=6)) as c:
                c.request("GET",f"/api/media/{pid}/{mid}",headers={"Cookie":self.cookie,**headers})
                r=c.getresponse()
                self.assertEqual(r.status,status)
                self.assertEqual(r.getheader("Cache-Control"),"no-store")
                return r.getheader("Content-Type"),r.read()
        channel=self.req()["channelId"]
        bot=self.register("editor")
        def send(kind,data,status=200,**props):
            media=dict(kind=kind,data=base64.b64encode(data).decode())
            return self.req("chat",dict(channelId=channel,media=media,requestId=kind,text="@editor teste",**props),status)
        send("image",b"<svg/>",400)
        send("image",png(1601),400)
        send("image",png(1)[:40],400)
        send("audio",b"bad",400)
        send("audio",bytes(1920002),400)
        self.assertEqual(self.req()["messages"],[])
        image=send("image",png(1)+b"extra")["message"]
        kind,data=read(image)
        self.assertEqual(kind,"image/png")
        self.assertTrue(data.startswith(b"\x89PNG"))
        self.assertNotIn(b"private-metadata",data)
        self.assertNotIn(b"extra",data)
        audio=send("audio",bytes(32000),replyTo=image)["message"]
        kind,data=read(audio)
        self.assertEqual(kind,"audio/wav")
        self.assertEqual(data[:4],b"RIFF")
        self.assertEqual(len(data),32044)
        self.assertEqual(read(audio,status=206,Range="bytes=8-11")[1],b"WAVE")
        read(audio,status=416,Range="bytes=99000-")
        self.assertEqual(self.req()["messages"][-1]["part"],dict(kind="audio",ms=1000))
        self.assertLess(len(json.dumps(self.req()["messages"])),2000)
        self.assertEqual(self.tool(bot,"wakeup")["mentions"][-1]["part"]["ms"],1000)
        other=self.req("projects",dict(action="create",name="Fora"))["id"]
        read(image,pid=other,status=404)
        self.req(f"chat/{image}",dict(action="answer",answers=[]),404,**{"X-Maracuja-Project":str(other)})
        self.login("visitante",self.req("invite",{},**{"X-Maracuja-Project":str(other)})["code"])
        read(audio,status=403)
        self.cookie=""
        read(image,status=401)
        self.req("voice/model",{},401)

    def test_bot_members(self):
        a=self.register("ana-bot")
        b=self.register("bia-bot",platform="Grok Bot")
        c=self.register("chat-only",False)
        self.assertEqual(self.mcp(a,"initialize")["protocolVersion"],"2025-11-25")
        self.mcp(a,"notifications/initialized",202)
        self.assertEqual(len(self.mcp(c)["tools"]),9)
        self.assertEqual(len(self.mcp(a)["tools"]),14)
        self.assertIsNone(self.req()["bots"][0]["identityChecked"])
        self.assertEqual(self.tool(a,"members")["you"],"ana-bot")
        self.assertTrue(self.req()["bots"][0]["identityChecked"])
        self.tool(c,"tasks",error=True)
        self.tool(a,"send",error=True,author="impersonator",text="x",requestId="x")
        self.mcp(a,status=403,Origin="https://other.example")
        self.mcp(a,status=403,Cookie=self.cookie)
        self.req("bots",dict(action="add",platform="MCP",handle="admin"),409)
        self.req("bots",dict(action="add",platform="MCP",handle="ANA-bot"),409)
        self.command("message",text="Teste @ANA-bot! @ana-bot conta uma vez. a@bia-bot")
        inbox=self.tool(a,"inbox")["messages"]
        self.assertEqual(len(inbox),1)
        self.assertFalse(self.tool(b,"inbox")["messages"])
        orig=inbox[0]["id"]
        self.stop(self.app)
        self.start()
        self.assertEqual(self.tool(a,"inbox")["messages"],inbox)
        args=dict(replyTo=orig,text="Olá @bia-bot",requestId="r1")
        sent=self.tool(a,"send",**args)
        self.assertEqual(sent,self.tool(a,"send",**args))
        self.tool(a,"send",error=True,text="outra",requestId="r1")
        self.assertFalse(self.tool(a,"inbox")["messages"])
        reply,=self.tool(b,"inbox")["messages"]
        self.assertEqual((reply["author"],reply["replyTo"]),("@ana-bot",orig))
        self.assertEqual(self.tool(b,"channel",after=orig)["messages"],[reply])
        self.tool(b,"ack",message=reply["id"],requestId="ack")
        self.assertFalse(self.tool(b,"inbox")["messages"])
        self.assertNotIn(a,json.dumps(self.req()))
        with open(self.db,"rb") as f:
            self.assertNotIn(a.encode(),f.read())
        new=self.req("bots",dict(action="rotate",handle="ana-bot"))["token"]
        self.mcp(a,status=401)
        self.mcp(new)
        self.assertIsNone(self.req()["bots"][0]["identityChecked"])
        self.tool(b,"members")
        self.req("bots",dict(action="revoke",handle="ana-bot"))
        self.mcp(new,status=401)
        self.assertEqual(len(self.req()["bots"]),2)
        code=self.req("invite",{})["code"]
        self.login("member",code)
        self.req("bots",dict(action="revoke",handle="bia-bot"),403)
        self.assertIsNone(self.req()["bots"][0]["seen"])
        self.assertIsNone(self.req()["bots"][0]["identityChecked"])

    def test_bot_display_names(self):
        # Older installs have a bot, messages and an active key before names exist.
        key=self.register("ultra-pm")
        self.tool(key,"members")
        self.tool(key,"send",text="Antes da mudança",requestId="before")
        self.command("message",text="@ultra-pm conferir")
        self.stop(self.app)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DROP TABLE bot_display_names")
        self.start()
        prior=self.req()
        self.assertIsNone(prior["bots"][0]["displayName"])
        rename=dict(action="rename",handle="ultra-pm",displayName="  Ultra   PM  ")
        self.assertEqual(self.req("bots",rename),dict(renamed=True,handle="ultra-pm"))
        self.stop(self.app)
        self.start()
        current=self.req()
        self.assertEqual(current["messages"],prior["messages"])
        self.assertEqual(current["bots"][0],dict(prior["bots"][0],displayName="Ultra PM"))
        info=self.tool(key,"members")
        self.assertEqual(info["you"],"ultra-pm")
        self.assertEqual(info["bots"][0]["displayName"],"Ultra PM")
        mention,=self.tool(key,"inbox")["messages"]
        self.tool(key,"send",text="Depois",replyTo=mention["id"],requestId="after")
        self.assertEqual(self.req()["messages"][-1]["author"],"@ultra-pm")
        self.assertFalse(self.tool(key,"inbox")["messages"])
        for invalid in ["x"*65,"@alguem","a\nb","b\u202ec"]:
            self.req("bots",dict(rename,displayName=invalid),400)
        self.req("bots",dict(rename,handle="outro"),404)
        self.req("bots",dict(action="rename",handle="ultra-pm"),400)
        self.req("bots",dict(action="add",handle="teste",displayName="@admin",platform="OpenBot"),400)
        self.req("bots",dict(action="add",handle="teste",displayName="Gestão de Produto",platform="OpenBot"))
        self.assertEqual(self.req()["bots"][0]["displayName"],"Gestão de Produto")
        self.req("bots",dict(rename,displayName=""))
        self.assertIsNone(self.req()["bots"][1]["displayName"])
        self.login("member",self.req("invite",{})["code"])
        self.req("bots",rename,403)

    def test_conversation_and_receipts(self):
        a=self.register("editor",False)
        b=self.register("pesquisa",False,"Grok Bot")
        self.command("message",status=404,text="@editor",replyTo=1)
        self.assertFalse(self.req()["messages"])
        self.command("message",text="@editor @pesquisa revisem")
        first=self.req()["messages"][0]
        self.assertEqual(first["receipts"],dict(editor="pending",pesquisa="pending"))
        self.assertEqual([x["pending"] for x in self.req()["bots"]],[1,1])
        self.tool(a,"send",text="Minha resposta",requestId="send",replyTo=first["id"])
        self.tool(b,"ack",message=first["id"],requestId="ack")
        first,second=self.req()["messages"]
        self.assertEqual(first["receipts"],dict(editor="replied",pesquisa="ack"))
        self.command("message",text="nota sem menção",replyTo=second["id"])
        self.assertFalse(self.tool(a,"inbox")["messages"])
        self.command("message",text="@editor e o prazo?",replyTo=second["id"])
        follow,=self.tool(a,"inbox")["messages"]
        route="messages/%d/context"%follow["id"]
        context=self.tool(a,"context",message=follow["id"])
        self.assertEqual(self.req(route),context)
        self.assertEqual([m["text"] for m in context["messages"]],["@editor @pesquisa revisem","Minha resposta","@editor e o prazo?"])
        self.tool(a,"context",message=9999,error=True)
        self.req("messages/9999/context",status=404)
        cookie=self.cookie
        self.cookie=""
        self.req(route,status=401)
        self.cookie=cookie
        parent=follow["id"]
        for n in range(14):
            self.command("message",text=str(n),replyTo=parent)
            parent=self.req()["messages"][-1]["id"]
        self.stop(self.app)
        self.start()
        window=self.tool(b,"context",message=parent)["messages"]
        self.assertEqual([m["text"] for m in window],list(map(str,range(2,14))))
        self.assertIsNotNone(window[0]["replyTo"])

    def test_bot_delegation(self):
        a=self.register("editor")
        b=self.register("revisor")
        c=self.register("visitante",False)
        self.tool(c,"create",error=True,title="n",requestId="n")
        self.tool(a,"create",error=True,title="n",requestId="n",to="visitante")
        self.assertFalse(self.req()["messages"])
        self.assertFalse(self.req()["tasks"])
        job=self.tool(a,"create",title="Conferir plano",requestId="new",to="editor")
        key=job["id"]
        self.tool(a,"delegate",id=key,to="revisor",version=job["version"],requestId="pass")
        current,=self.tool(b,"tasks",id=key)["tasks"]
        self.assertEqual(current["owner"],"@revisor")
        self.assertEqual(self.tool(b,"inbox")["messages"][0]["task"],key)
        self.tool(a,"submit",error=True,id=key,version=2,requestId="wrong",text="não")
        self.tool(b,"submit",error=True,id=key,version=1,requestId="old",text="não")
        result=self.tool(b,"submit",id=key,version=2,requestId="ok",text="Revisado")
        self.assertEqual(result["status"],"review")
        self.tool(b,"approve",error=True,id=key,version=3,requestId="a")
        self.command("approve",id=key,version=3)
        self.assertEqual(self.req()["tasks"][0]["status"],"done")
        key=self.command("create",text="Uma tarefa")["id"]
        self.command("delegate",id=key,version=0,agent="@editor")
        self.assertEqual(self.req()["tasks"][0]["agent"],"@editor")
        self.command("return",id=key,version=1)

    def test_request_presets_preserve_human_decisions(self):
        presets = {p["id"]: p for p in self.req("catalog")["presets"]}
        self.assertEqual(presets["livre"]["rules"], "")
        for name, cue in (("pm", "restrições"), ("revisor", "contraexemplo"),
                          ("pesquisador", "fontes"), ("dev", "viabilidade")):
            preset = presets[name]
            self.assertIn(cue, (preset["role"] + preset["rules"]).lower())
            self.assertIn("autoriza", preset["rules"].lower())
            key = self.register(name, platform="Claude Code")
            fields = {k: preset[k] for k in ("role", "rules", "tone")}
            self.req("bots/profile", dict(handle=name, preset=name, **fields))
            profile = self.tool(key, "wakeup")["profile"]
            for field, value in fields.items():
                self.assertEqual(profile[field], value)

    def test_request_plan_uses_only_selected_ancestors(self):
        self.mock.planner_prompts = []
        def message(text, parent=None):
            self.command("message", text=text, replyTo=parent)
            return self.req()["messages"][-1]["id"]
        other = message("Outro assunto")
        root = message("Só pedidos filtrados. Excluir telefones.")
        skip = message("Nota que fica no canal", root)
        source = message("Gerar o CSV.", skip)
        tid = self.command("create", source=source)["id"]
        start = dict(id=tid, version=0, agent="LLM")
        self.command("start", 409, **start)
        for bad in ([other], [root, root], [source]):
            self.command("start", 400, context=bad, **start)
        self.assertEqual(self.mock.planner_prompts, [])
        self.command("start", context=[root], **start)
        for _ in range(100):
            card = self.req()["tasks"][0]
            if card["status"] == "review":
                break
            time.sleep(.04)
        self.assertEqual(card["status"], "review")
        prompt, = self.mock.planner_prompts
        self.assertIn("Gerar o CSV.", prompt)
        self.assertIn("Só pedidos filtrados. Excluir telefones.", prompt)
        self.assertNotIn("Nota que fica", prompt)
        self.assertNotIn("Outro assunto", prompt)
        self.assertEqual(card["replyTo"], skip)
        self.assertEqual(card["history"][0]["context"], [root])
        self.assertEqual(self.req("attempts")["items"][0]["contexts"][0]["rules"], [])
        self.assertNotIn("pedidos filtrados", json.dumps(card))
        self.command("approve", id=tid, version=2)
        self.assertEqual(self.req()["tasks"][0]["history"][-1]["kind"], "plan")

    def test_request_review_survives_reload_but_not_scope_change(self):
        writer = self.register("writer")
        for mode in ("human", "bot", "area"):
            tid = self.command("create", text="Exportar CSV", area="Exportação")["id"]
            self.command("delegate", id=tid, agent="@writer", version=0)
            self.tool(writer, "submit", id=tid, version=1, text="CSV pronto", requestId=mode)
            if mode == "bot":
                self.tool(writer, "edit", id=tid, version=2, title="Exportar PDF", requestId="edit")
            else:
                fields = dict(area="Impressão") if mode == "area" else dict(text="Exportar PDF")
                self.command("edit", id=tid, version=2, **fields)
            self.command("approve", 409, id=tid, version=2)
            self.stop(self.app)
            self.start()
            self.command("approve", 409, id=tid, version=3)
            state = self.req()
            self.assertIn(tid, state["stale"])
            self.assertEqual(state["tasks"][0]["history"][1]["request"]["title"], "Exportar CSV")
            self.assertTrue(state["tasks"][0]["history"][2]["note"])
            self.assertEqual(self.req("attempts")["items"][0]["result"], "submitted")
            self.command("revise", id=tid, version=3, text="Refazer com o novo pedido")
            self.command("delegate", id=tid, version=4, agent="@writer")
            self.tool(writer, "submit", id=tid, version=5, text="Nova entrega", requestId="new-"+mode)
            self.command("edit", id=tid, version=6, tag="Design")
            self.command("approve", id=tid, version=7)
            self.command("edit", id=tid, version=8, text="Título de arquivo")
            card = self.req()["tasks"][0]
            self.assertEqual(card["status"], "done")
            self.assertEqual(card["history"][7]["proposal"], 6)
            self.assertEqual(card["history"][5]["request"]["title"],
                             "Exportar CSV" if mode == "area" else "Exportar PDF")

    def test_request_manual_close_is_not_acceptance(self):
        self.register("writer")
        tid = self.command("create", text="Exportar")["id"]
        self.command("delegate", id=tid, agent="@writer", version=0)
        self.command("complete", id=tid, version=1)
        self.command("complete", 409, id=tid, version=2)
        other = self.command("create", text="Manual")["id"]
        self.assertNotIn("replyTo", self.req()["tasks"][0])
        self.command("complete", id=other, version=0)
        self.stop(self.app)
        self.start()
        row, = self.req("attempts")["items"]
        self.assertEqual((row["result"], row["closedBy"]), ("manual", "admin"))
        self.assertGreaterEqual(row["elapsedMs"], 0)
        self.assertIsNone(row["costUsd"])

    def test_request_new_assignment_required_after_material_edit(self):
        key = self.register("writer")
        tid = self.command("create", text="Exportar CSV")["id"]
        self.command("delegate", id=tid, agent="@writer", version=0)
        self.command("edit", id=tid, version=1, text="Exportar PDF")
        self.command("edit", id=tid, version=2, text="Exportar CSV")
        self.assertIn(tid, self.req()["stale"])
        self.tool(key, "submit", error=True, id=tid, version=3, text="Entrega antiga", requestId="old")
        self.command("return", id=tid, version=3)
        self.command("delegate", id=tid, agent="@writer", version=4)
        self.tool(key, "submit", id=tid, version=5, text="Refeito", requestId="new")
        self.command("approve", id=tid, version=6)
        self.assertEqual([r["result"] for r in self.req("attempts")["items"]], ["accepted", "returned"])

    def test_request_rule_versions_prepared_for_assignee(self):
        key = self.register("writer")
        other = self.register("other")
        origin = self.command("create", text="Formato")["id"]
        self.command("delegate", id=origin, version=0, agent="@writer")
        self.tool(key, "submit", id=origin, version=1, text="CSV", requestId="s")
        rule = dict(area="CSV", rule="Usar vírgula", reason="Compatibilidade")
        self.command("revise", id=origin, version=2, text="Rever", decision=rule)
        tid = self.command("create", text="Relatório", area="CSV")["id"]
        self.command("delegate", id=tid, version=0, agent="@writer")
        def attempt():
            return self.req("attempts")["items"][0]
        self.tool(other, "tasks", id=tid)
        self.assertEqual(attempt()["contexts"], [])
        self.tool(key, "wakeup")
        self.tool(key, "tasks", id=tid)
        self.command("replaceDecision", id=origin, version=3,
                     decision=dict(rule, rule="Usar ponto e vírgula", origin=3, version=1))
        self.tool(key, "tasks", id=tid)
        self.req("projects", dict(action="shareDecisions", enabled=False))
        self.assertEqual(self.tool(key, "tasks", id=tid)["tasks"][0]["decisions"], [])
        self.stop(self.app)
        self.start()
        self.assertEqual(attempt()["request"]["rules"], [[origin, 3, 1]])
        self.assertEqual([v["rules"] for v in attempt()["contexts"]], [[[origin,3,1]], [[origin,3,2]], []])
        self.assertIn(tid, self.req()["stale"])

    def test_request_rule_and_authority_change(self):
        key = self.register("writer")
        def submit(name):
            tid = self.command("create", text="Exportar", area="Pedidos")["id"]
            self.command("delegate", id=tid, version=0, agent="@writer")
            self.tool(key, "submit", id=tid, version=1, text="Pronto", requestId=name)
            return tid
        origin = submit("origin")
        rule = dict(area="Pedidos", rule="Usar vírgula", reason="Compatibilidade")
        self.command("revise", id=origin, version=2, text="Separador", decision=rule)
        tid = submit("test")
        self.command("replaceDecision", id=origin, version=3,
                     decision=dict(rule, rule="Usar ponto e vírgula", origin=3, version=1))
        self.command("approve", 409, id=tid, version=2)
        self.assertEqual(self.req("attempts")["items"][0]["request"]["rules"], [[origin, 3, 1]])
        other = submit("another")
        self.req("bots", dict(action="restrict", handle="writer"))
        self.command("approve", 409, id=other, version=2)

    def test_task_editing(self):
        pm=self.register("pm")
        chat_only=self.register("ouvinte",False)
        key=self.command("create",text="Texto inicial",tag="Produto")["id"]
        self.command("edit",400,id=key,version=0,text=" ")
        self.command("edit",400,id=key,version=0,tag="Invalida")
        self.command("edit",409,id=key,version=9,text="Versão errada")
        self.command("edit",id=key,version=0,text="Texto ajustado pelo humano",tag="Engenharia")
        task,=self.req()["tasks"]
        self.assertEqual(task["title"],"Texto ajustado pelo humano")
        self.assertEqual(task["tag"],"Engenharia")
        self.assertEqual(task["history"][-1]["action"],"edit")
        # Move to done and verify both human and MCP bot can still edit a completed card
        self.command("complete",id=key,version=1)
        self.tool(chat_only,"edit",error=True,id=key,version=2,title="Bloqueado",requestId="no-board")
        self.tool(pm,"edit",error=True,id=key,version=1,title="Versão velha",requestId="stale")
        res=self.tool(pm,"edit",id=key,version=2,title="Texto corrigido pelo PM",tag="Design",requestId="pm-edit-1")
        self.assertEqual(res["title"],"Texto corrigido pelo PM")
        self.assertEqual(res["tag"],"Design")
        self.assertEqual(res["status"],"done")
        self.assertEqual(res["version"],3)
        # Replaying same requestId returns identical receipt without duplicating history
        replay=self.tool(pm,"edit",id=key,version=2,title="Texto corrigido pelo PM",tag="Design",requestId="pm-edit-1")
        self.assertEqual(replay,res)
        listed,=self.tool(pm,"tasks",id=key)["tasks"]
        self.assertEqual(listed["title"],"Texto corrigido pelo PM")
        self.assertEqual(listed["tag"],"Design")
        self.assertEqual(listed["version"],3)
        self.command("edit",id=key,version=3,text="Revisão final em concluído")
        final,=self.req()["tasks"]
        self.assertEqual(final["title"],"Revisão final em concluído")
        self.assertEqual(final["status"],"done")
        self.assertEqual(len(final["history"]),4)

    def test_task_origin(self):
        token=self.register("editor")
        default=self.req()["channelId"]
        channel=self.req("channels",dict(action="create",name="clientes"))["id"]
        before=int(time.time()*1000)
        board=self.command("create",text="Pelo quadro")["id"]
        self.command("message",channelId=channel,text="Pela conversa")
        message,=self.req(f"state?channel={channel}")["messages"]
        chat=self.command("create",source=message["id"])["id"]
        bot=self.tool(token,"create",title="Pelo bot",requestId="origin")["id"]
        tasks=self.req()["tasks"]
        self.assertEqual([t["id"] for t in tasks],[bot,chat,board])
        self.assertEqual([(t["channel"],t["by"]) for t in tasks],
                         [(default,"@editor"),(channel,message["author"]),(default,self.req()["name"])])
        self.assertEqual(tasks[1]["created"],message["created"])
        for t in tasks:
            self.assertTrue(before<=t["created"]<=int(time.time()*1000))
        self.command("take",id=chat,version=0)
        self.assertEqual(self.req()["tasks"][1]["created"],message["created"])
        with closing(sqlite3.connect(self.db)) as db, db:
            stored=db.execute("SELECT payload FROM tasks WHERE id=?",(chat,)).fetchone()[0]
            self.assertFalse({"created","channel","by"}&set(json.loads(stored)))
            db.execute("PRAGMA foreign_keys=OFF")
            db.execute("UPDATE tasks SET source=9999 WHERE id=?",(board,))
            db.execute("UPDATE projects SET revision=revision+1")
        orphan=self.req()["tasks"][2]
        self.assertEqual((orphan["id"],orphan["created"],orphan["channel"],orphan["by"]),(board,None,None,None))

    def test_human_mentions(self):
        admin=self.cookie
        token=self.register("lia",platform="MCP")
        channel=self.req("channels",dict(action="create",name="produto"))["id"]
        here=self.req()["channelId"]
        self.login("Lia.S",self.req("invite",{})["code"])
        member=self.cookie
        self.command("message",text="@lia.s eu mesma")
        self.cookie=admin
        self.login("2_leitores",self.req("invite",dict(role="viewer"))["code"])
        viewer=self.cookie
        self.cookie=admin
        self.command("message",text="mail@lia.s @@lia.s @lia.silva @lia.s-á @lia.sé")
        self.command("message",text="Oi @LIA.s, @lia.s e @2_leitores.")
        mid=self.req()["messages"][-1]["id"]
        self.assertFalse(self.tool(token,"inbox")["messages"])
        self.tool(token,"send",text="@Lia.S.",channelId=channel,requestId="reply")
        self.assertEqual(self.req()["unread"],dict(counts={},messages=[]))
        self.cookie=member
        expected=dict(counts={str(here):1,str(channel):1},messages=[mid])
        self.assertEqual(self.req()["unread"],expected)
        self.req("account/profile",dict(name="Lia.Exemplo"))
        self.stop(self.app)
        self.start()
        self.assertEqual(self.req()["unread"],expected)
        self.cookie=admin
        self.command("message",text="@lia.exemplo @lia.")
        newer=self.req()["messages"][-1]["id"]
        self.assertEqual([m["id"] for m in self.tool(token,"inbox")["messages"]],[newer])
        sender=self.listen()
        self.cookie=member
        reads=self.listen()
        revision=self.req()["revision"]
        self.req("mentions/read",dict(channelId=here,messages=[]),400)
        self.req("mentions/read",dict(channelId=here,messages=[mid]*101),400)
        for ch in [channel,here,here]:
            self.req("mentions/read",dict(channelId=ch,messages=[mid]),204)
        self.assertEqual(reads.get(timeout=3),("message","refresh"))
        self.assertEqual(self.heard(sender,.15),[])
        self.assertEqual(self.heard(reads,.15),[])
        self.assertEqual(self.req()["revision"],revision)
        self.assertEqual(self.req()["unread"],dict(counts=expected["counts"],messages=[newer]))
        self.cookie=viewer
        self.assertEqual(self.req()["unread"],dict(counts={str(here):1},messages=[mid]))
        self.req("mentions/read",dict(channelId=here,messages=[mid]),204)
        self.assertEqual(self.req()["unread"]["counts"],{})
        self.cookie=admin
        self.req("channels",dict(action="remove",id=channel))
        self.cookie=member
        self.assertEqual(self.req()["unread"]["counts"],{str(here):1})

    def test_human_mentions_are_private_to_the_project(self):
        admin=self.cookie
        pid=self.req("projects",dict(action="create",name="Outro"))["id"]
        other={"X-Maracuja-Project":str(pid)}
        self.login("Ana",self.req("invite",{})["code"])
        ana=self.cookie
        self.cookie=admin
        self.req("commands",dict(action="message",text="@ana"),**other)
        self.command("message",text="@ana")
        state=self.req()
        read=dict(channelId=state["channelId"],messages=[state["messages"][-1]["id"]])
        self.cookie=ana
        self.req("mentions/read",read,403,**other)
        self.cookie=admin
        self.req("projects",dict(action="grant",name="Ana",grant=dict(role="member")),**other)
        self.cookie=ana
        self.assertEqual(self.req(**other)["unread"]["counts"],{})
        self.req("mentions/read",read,404,**other)
        self.assertEqual(self.req()["unread"]["messages"],read["messages"])
        self.cookie=admin
        self.req("projects",dict(action="remove",name="Ana"))
        self.req("projects",dict(action="grant",name="Ana",grant=dict(role="member")))
        self.cookie=ana
        self.assertEqual(self.req()["unread"]["counts"],{})
        self.cookie=""
        self.req("mentions/read",read,401)

    def test_channel_lifecycle_and_bot_delivery(self):
        token=self.register("ultra-pm")
        default=self.req()["channelId"]
        self.assertFalse(self.req()["bots"][0]["wakeConfigured"])
        self.req("channels",dict(action="remove",id=default),409)
        for name in ("", "###", "produto!", "a"*41):
            self.req("channels",dict(action="create",name=name),400)
        channel=self.req("channels",dict(action="create",name="#Plano  de Ação"))["id"]
        self.req("channels",dict(action="create",name="plano-de-ação"),409)
        route=f"state?channel={channel}"
        self.command("message",text="geral")
        self.command("message",channelId=channel,text="@ultra-pm teste")
        self.assertEqual([m["text"] for m in self.req()["messages"]],["geral"])
        message,=self.req(route)["messages"]
        mid=message["id"]
        self.assertEqual(message["receipts"],{"ultra-pm":"pending"})
        self.assertNotIn("fetched",message)
        self.assertEqual(self.tool(token,"members")["channels"],self.req()["channels"])
        self.assertNotIn("fetched",self.req(route)["messages"][0])
        self.assertFalse(self.mock.calls)
        mention,=self.tool(token,"inbox")["messages"]
        self.assertEqual((mention["channelId"],mention["channel"]),(channel,"plano-de-ação"))
        self.assertTrue(self.req(route)["messages"][0]["fetched"]["ultra-pm"])
        self.assertEqual(self.req()["bots"][0]["pending"],1)
        self.req("channels",dict(action="rename",id=channel,name="Equipe"))
        self.assertEqual(self.tool(token,"context",message=mid)["channel"],"equipe")
        self.command("message",409,text="errado",channelId=default,replyTo=mid)
        self.tool(token,"send",error=True,text="errado",channelId=default,replyTo=mid,requestId="wrong")
        self.tool(token,"send",text="certo",replyTo=mid,requestId="right")
        self.tool(token,"send",text="outro",channelId=channel,requestId="second")
        self.assertEqual([m["text"] for m in self.tool(token,"channel",channelId=channel)["messages"]],
                         ["@ultra-pm teste","certo","outro"])
        self.assertEqual(self.req(route)["messages"][0]["receipts"],{"ultra-pm":"replied"})
        self.assertEqual(len(self.tool(token,"channel")["messages"]),1)
        task=self.command("create",source=mid)["id"]
        self.command("message",channelId=channel,text="@ultra-pm pendente")
        self.stop(self.app)
        self.start()
        self.assertEqual(self.req(route)["channels"][1]["name"],"equipe")
        self.req("channels",dict(action="remove",id=channel))
        self.assertEqual(self.req(route)["channelId"],default)
        self.assertEqual(self.req()["tasks"][0]["id"],task)
        self.assertEqual(self.req()["bots"][0]["pending"],0)
        self.assertFalse(self.tool(token,"inbox")["messages"])
        self.req(f"messages/{mid}/context",status=404)
        self.tool(token,"channel",channelId=channel,error=True)
        self.tool(token,"send",error=True,text="tarde",replyTo=mid,requestId="late")
        self.command("message",404,text="tarde",channelId=channel)
        new=self.req("channels",dict(action="create",name="equipe"))["id"]
        self.assertNotEqual(channel,new)
        self.req("channels",dict(action="remove",id=default))
        self.command("message",text="novo padrão")
        self.assertEqual(self.req()["channelId"],new)
        self.assertEqual([m["text"] for m in self.req()["messages"]],["novo padrão"])

    def test_channel_upgrade_and_legacy_writes(self):
        pid=self.req("projects",dict(action="create",name="Segundo"))["id"]
        headers={"X-Maracuja-Project":str(pid)}
        self.command("message",text="Primeiro")
        self.req("commands",dict(action="message",text="Segundo"),**headers)
        self.stop(self.app)
        # Recreate the pre-channel schema with two populated projects.
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                DROP TRIGGER legacy_message_channel;
                DROP TRIGGER project_channel;
                DROP INDEX channel_messages;
                ALTER TABLE messages DROP COLUMN channel_id;
                ALTER TABLE bot_inbox DROP COLUMN fetched;
                DROP TABLE channels;
            """)
        self.start()
        self.assertEqual([m["text"] for m in self.req()["messages"]],["Primeiro"])
        self.assertEqual([m["text"] for m in self.req(**headers)["messages"]],["Segundo"])
        self.stop(self.app)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT INTO messages(text,bot,created,author,pid) VALUES('Antigo',0,1,'Admin',?)",(pid,))
        self.start()
        self.assertEqual([m["text"] for m in self.req(**headers)["messages"]],["Segundo","Antigo"])

    def test_channel_permissions(self):
        channel=self.req("channels",dict(action="create",name="restrito"))["id"]
        pid=self.req("projects",dict(action="create",name="Segundo"))["id"]
        headers={"X-Maracuja-Project":str(pid)}
        self.assertEqual(self.req(**headers)["channels"][0]["name"],"engenharia")
        self.req("commands",dict(action="message",text="fora",channelId=channel),404,**headers)
        self.req("channels",dict(action="remove",id=channel),404,**headers)
        self.req("channels",dict(action="rename",id=channel,name="x"),404,**headers)
        self.login("membro",self.req("invite",{})["code"])
        for action in ("create","rename","remove"):
            self.req("channels",dict(action=action,id=channel,name="outro"),403)
        self.command("message",channelId=channel,text="oi")

    def test_typing_reaches_only_the_project(self):
        admin=self.cookie
        channel=self.req("channels",dict(action="create",name="produto"))["id"]
        old=self.req("channels",dict(action="create",name="antigo"))["id"]
        self.req("channels",dict(action="remove",id=old))
        pid=self.req("projects",dict(action="create",name="Segundo"))["id"]
        other={"X-Maracuja-Project":str(pid)}
        foreign=self.req(**other)["channelId"]
        member_code=self.req("invite",{})["code"]
        viewer_code=self.req("invite",dict(role="viewer"))["code"]
        self.login("lia",member_code)
        member=self.cookie
        self.login("caio",viewer_code)
        viewer=self.cookie
        before=self.req()["revision"]
        watching=self.listen()
        self.cookie=admin
        here,there=self.listen(),self.listen(pid)
        self.cookie=member
        began=int(time.time()*1000)
        self.req("typing",dict(channelId=channel),204)
        ended=int(time.time()*1000)
        notices=[self.typed(events,False) for events in (here,watching)]
        self.assertEqual(notices[0],notices[1])
        at=notices[0].pop("at")
        self.assertIs(type(at),int)
        self.assertTrue(began<=at<=ended,(began,at,ended))
        self.assertEqual(notices[0],dict(channelId=channel,name="lia"))
        self.assertEqual(self.heard(here)+self.heard(watching,.1)+self.heard(there,.1),[])
        self.assertEqual(self.req()["revision"],before)
        for refused in (foreign,old,999):
            self.req("typing",dict(channelId=refused),404)
        self.req("typing",dict(channelId=foreign),403,**other)
        for body in (dict(channelId=channel,text="rascunho"),{},dict(channelId="x")):
            self.req("typing",body,422)
        self.cookie=viewer
        self.req("typing",dict(channelId=channel),403)
        self.cookie=""
        self.req("typing",dict(channelId=channel),401)
        self.assertEqual(self.heard(here)+self.heard(watching,.1)+self.heard(there,.1),[])
        self.cookie=admin
        self.req("typing",dict(channelId=foreign),204,**other)
        self.assertEqual(self.typed(there),dict(channelId=foreign,name="admin"))
        self.assertEqual(self.heard(here)+self.heard(watching,.1),[])
        self.assertEqual(self.req()["revision"],before)
        self.command("message",text="oi",channelId=channel)
        self.assertEqual(here.get(timeout=3),("message","refresh"))

    def test_typing_stops_when_access_ends(self):
        admin=self.cookie
        channel=self.req()["channelId"]
        self.login("lia",self.req("invite",{})["code"])
        member=self.cookie
        removed=self.listen()
        self.cookie=admin
        control=self.listen()
        self.req("typing",dict(channelId=channel),204)
        notice=dict(channelId=channel,name="admin")
        self.assertEqual(self.typed(removed),notice)
        self.assertEqual(self.typed(control),notice)
        self.req("projects",dict(action="remove",name="lia"))
        self.assertEqual(control.get(timeout=3),("message","refresh"))
        self.req("typing",dict(channelId=channel),204)
        self.assertEqual(self.typed(control),notice)
        self.assertNotIn("typing",[kind for kind,_ in self.heard(removed)])
        self.req("projects",dict(action="grant",name="lia",grant=dict(role="member")))
        self.assertEqual(removed.get(timeout=3),("message","refresh"))
        self.assertEqual(control.get(timeout=3),("message","refresh"))
        self.req("typing",dict(channelId=channel),204)
        self.assertEqual(self.typed(removed),notice)
        self.assertEqual(self.typed(control),notice)
        self.cookie=member
        self.req("session",method="DELETE")
        self.cookie=admin
        self.assertEqual(control.get(timeout=3),("message","refresh"))
        self.req("typing",dict(channelId=channel),204)
        self.assertEqual(self.typed(control),notice)
        self.assertNotIn("typing",[kind for kind,_ in self.heard(removed)])

    def test_animation_module(self):
        conn=http.client.HTTPConnection("127.0.0.1",self.port,timeout=6)
        self.addCleanup(conn.close)
        conn.request("GET","/maracujas.mjs")
        response=conn.getresponse()
        self.assertEqual(response.status,200)
        self.assertEqual(response.getheader("Content-Type"),"text/javascript; charset=utf-8")
        with open("web/maracujas.mjs","rb") as source:
            self.assertEqual(response.read(),source.read())

    def test_first_steps_only_for_a_new_account(self):
        def enter(name, invite=None):
            return self.req("session",dict(name=name,invite=invite,password="exemplo-local-1234"))
        invite=self.req("invite",dict(role="viewer"))["code"]
        self.assertFalse(enter("admin").get("created",False))
        account=enter("reader",invite)
        self.assertTrue(account["created"])
        self.assertEqual(self.req()["project"]["role"], "viewer")
        self.assertFalse(enter("reader").get("created",False))
        enter("admin")
        self.req("projects",dict(action="create",name="Outro"))
        another=self.req("invite",dict(role="viewer"),**{"X-Maracuja-Project":"2"})
        self.assertFalse(enter("reader",another["code"]).get("created",False))

    def test_interface_weight(self):
        files=("index.html","style.css","app.mjs","i18n.mjs","maracujas.mjs","gabarito.woff2")
        self.assertLessEqual(sum(os.path.getsize("web/"+name) for name in files),370_000)

    def test_automatic_openbot(self):
        url=self.base+"/v1/mcp/team"
        token=self.register("editor")
        self.stop(self.app)
        self.env["OPENBOT_MCP_URL"]=url
        self.start()
        data=dict(handle="editor",url=url,key="test-provider",agent="agent-editor")
        def setup(action,status=200,**fields):
            return self.req("bots/openbot",dict(data,action=action,**fields),status)
        for invalid in (self.base+"/hook","https://localhost/v1/mcp/abc","https://openbot.run.evil.test/v1/mcp/foo",
                        "https://hooks.openbot.run/v1/mcp/abc?key=x","https://user@hooks.openbot.run/v1/mcp/abc"):
            setup("discover",400,url=invalid)
        setup("discover",400,key="bad")
        self.mock.no_chats=True
        setup("discover",400)
        self.mock.no_chats=False
        self.assertEqual([a["name"] for a in setup("discover")["agents"]],["Editor","Grok"])
        setup("enable",400,agent="agent-old")
        self.command("message",text="@editor antiga")
        setup("enable")
        self.assertEqual(self.req()["bots"][0]["automatic"],"Editor")
        self.assertNotIn("test-provider",json.dumps(self.req()))
        with closing(sqlite3.connect(self.db)) as db:
            raw=db.execute("SELECT credential FROM openbot_routes").fetchone()[0]
            self.assertNotIn(b"test-provider",raw)
            self.assertNotIn(url.encode(),raw)
        self.stop(self.app)
        self.start()
        self.assertTrue(self.req()["bots"][0]["wakeConfigured"])
        self.assertEqual(setup("check"),dict(name="Editor",busy=False))
        self.mock.no_chats=True
        setup("check",400)
        self.mock.no_chats=False
        second=self.register("other")
        self.tool(second,"send",text="@editor de bot",requestId="bot")
        channel=self.req("channels",dict(action="create",name="teste"))["id"]
        owner=self.cookie
        self.login("lia",self.req("invite",{})["code"])
        setup("check",403)
        setup("retry",403,message=1)
        setup("disable",403)
        setup("discover",403)
        self.command("message",text="@editor conteúdo privado",channelId=channel)
        self.cookie=owner
        for _ in range(80):
            if self.req()["bots"][0]["wake"]=="accepted":break
            time.sleep(.05)
        else:self.fail("O aviso não foi aceito")
        notice,=[a for n,a in self.mock.calls if n=="send_chat_message"]
        self.assertEqual(notice["agentId"],"agent-editor")
        self.assertIn("[3]",notice["text"])
        self.assertNotIn("conteúdo privado",notice["text"])
        self.assertEqual(self.req(f"state?channel={channel}")["messages"][0]["notices"]["editor"]["status"],"accepted")
        setup("retry",409,message=3)
        setup("retry",409,message=2)
        self.tool(token,"send",text="resposta",replyTo=3,requestId="reply")
        setup("retry",409,message=3)
        self.assertEqual(self.req(f"state?channel={channel}")["messages"][0]["receipts"]["editor"],"replied")
        setup("disable")
        self.assertFalse(self.req()["bots"][0]["wakeConfigured"])
        setup("enable",pending=True)
        for _ in range(80):
            if self.req()["bots"][0]["wake"]=="accepted":break
            time.sleep(.05)
        notices=[a for n,a in self.mock.calls if n=="send_chat_message"]
        self.assertEqual(len(notices),2)
        self.assertIn("[1]",notices[1]["text"])
        self.req("bots",dict(action="revoke",handle="editor"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM openbot_routes").fetchone()[0],0)

    def authorize_openbot(self, handle, allow=True, mode="existing", client="OpenBot"):
        uri="https://example.test/finish"
        resource=f"http://127.0.0.1:{self.port}/mcp"
        with closing(http.client.HTTPConnection("127.0.0.1",self.port,timeout=5)) as conn:
            conn.request("POST","/oauth/register",json.dumps(dict(client_name=client,redirect_uris=[uri])),
                         {"Content-Type":"application/json"})
            cid=json.loads(conn.getresponse().read())["client_id"]
            verifier="local-only-code-verifier-0123456789-abcdefghijk"
            proof=base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
            auth=dict(client_id=cid,redirect_uri=uri,response_type="code",code_challenge=proof,
                      code_challenge_method="S256",state="test",resource=resource)
            inspected=self.req("oauth/inspect",auth)
            result=self.req("oauth/decision",dict(authorization=auth,action="approve",mode=mode,
                            project=1,handle=handle,allowWake=allow))
            code=urllib.parse.parse_qs(urllib.parse.urlparse(result["redirectTo"]).query)["code"][0]
            body=urllib.parse.urlencode(dict(grant_type="authorization_code",code=code,redirect_uri=uri,
                                             client_id=cid,code_verifier=verifier,resource=resource))
            conn.request("POST","/oauth/token",body,{"Content-Type":"application/x-www-form-urlencoded"})
            token=json.loads(conn.getresponse().read())["access_token"]
            self.assertNotIn("maracuja_register_wake",[t["name"] for t in self.mcp(token)["tools"]])
            return token,next((b["canPair"] for b in inspected["projects"][0]["bots"] if b["handle"]==handle),None)

    def test_openbot_oauth_to_first_reply(self):
        hook=self.base+"/v1/webhooks/agent"
        self.stop(self.app)
        self.env["OPENBOT_TEST_WEBHOOK"]=hook
        self.start()
        handle="editor"
        self.register(handle)
        self.command("message",text="@editor antes")
        # The bot selected by the owner, not the client label, determines the webhook protocol.
        token,eligible=self.authorize_openbot(handle,client="MCP")
        self.assertTrue(eligible)
        ticket=self.tool(token,"members")["webhookTicket"]
        def resume(status=200):
            self.req("bots/openbot",dict(action="prepare",handle=handle),status)
        resume()
        self.assertEqual(self.tool(token,"members")["webhookTicket"],ticket)
        self.assertNotIn(ticket,json.dumps(self.req()))
        with closing(http.client.HTTPConnection("127.0.0.1",self.port,timeout=5)) as conn:
            conn.request("POST","/hooks/openbot/pair",json.dumps(dict(url=hook,key="whsec_"+"A"*43+"=")),
                         {"Content-Type":"application/json","Authorization":"Bearer "+ticket})
            self.assertTrue(json.loads(conn.getresponse().read())["waitingForMcp"])
        resume()
        member=self.tool(token,"members")
        self.assertTrue(member["webhookPending"])
        self.assertNotIn("webhookTicket",member)
        self.assertNotIn("webhookConfirmed",member)
        (_,event),=self.mock.calls
        self.assertEqual(event["body"]["data"]["ids"],[])
        proof=event["body"]["data"]["challenge"]
        self.assertTrue(self.tool(token,"members",confirmWebhook=proof)["webhookConfirmed"])
        current=self.tool(token,"members")
        self.assertEqual(current["you"],handle)
        self.assertTrue(current["webhookConfirmed"])
        self.assertNotIn("webhookPending",current)
        self.assertNotIn("webhookTicket",current)
        listed=next(bot for bot in current["bots"] if bot["handle"]==handle)
        self.assertIs(listed["webhook"],False)
        self.assertIsNone(listed["wakeConfigured"])
        self.assertNotIn("webhookConfirmed",listed)
        resume(409)
        again,eligible=self.authorize_openbot(handle)
        self.assertFalse(eligible)
        self.assertNotIn("webhookTicket",self.tool(again,"members"))
        self.assertTrue(self.tool(again,"members")["webhookConfirmed"])
        self.command("message",text="@editor nova")
        for _ in range(100):
            if len(self.mock.calls)>1:break
            time.sleep(.05)
        _,(_,notice)=self.mock.calls
        self.assertEqual(notice["body"],dict(type="mention.created",data=dict(handle=handle,ids=[2])))
        self.tool(again,"send",replyTo=2,text="Estou aqui",requestId="m-editor-2")
        posts=self.req()["messages"]
        self.assertEqual(posts[0]["receipts"][handle],"pending")
        self.assertEqual(posts[1]["receipts"][handle],"replied")

    def test_openbot_oauth_requires_owner_and_consent(self):
        token,_=self.authorize_openbot("loja",allow=False,mode="new")
        self.assertNotIn("webhookTicket",self.tool(token,"members"))
        self.req("bots/openbot",dict(action="prepare",handle="loja"))
        self.assertIn("webhookTicket",self.tool(token,"members"))
        self.req("bots/openbot",dict(action="cancel",handle="loja"))
        self.assertNotIn("webhookTicket",self.tool(token,"members"))
        token,_=self.authorize_openbot("suporte",mode="new")
        self.assertIn("webhookTicket",self.tool(token,"members"))
        self.assertEqual(self.tool(token,"wakeup")["pendingCount"],0)
        admin=self.cookie
        self.login("bia",self.req("invite",dict(proposals=True))["code"])
        member=self.cookie
        self.req("bots",dict(action="request",handle="equipe-b",platform="OpenBot"))
        self.cookie=admin
        self.req("bots",dict(action="approve",handle="equipe-b"))
        other,eligible=self.authorize_openbot("equipe-b")
        self.assertFalse(eligible)
        self.assertNotIn("webhookTicket",self.tool(other,"members"))
        self.req("bots/openbot",dict(action="prepare",handle="equipe-b"),403)
        self.cookie=member
        owner,eligible=self.authorize_openbot("equipe-b")
        self.assertTrue(eligible)
        self.assertIn("webhookTicket",self.tool(owner,"members"))

    def test_openbot_legacy_window_and_publish_permission(self):
        handle="arquivo"
        token=self.register(handle)
        # A previous release could leave a generic window open for this platform.
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute("INSERT INTO wake_pairing(handle,expires,pending) VALUES(?,?,0)",
                       (handle,int(time.time()*1000)+60000))
        self.assertNotIn("maracuja_register_wake",[t["name"] for t in self.mcp(token)["tools"]])
        reply=self.mcp(token,"tools/call",params=dict(name="maracuja_register_wake",
                       arguments=dict(url=self.base+"/grok-hook",requestId="wrong-route",token="test-provider")))
        self.assertTrue(reply["isError"])
        self.assertEqual(self.mock.calls,[])
        self.req("bots",dict(action="policy",handle=handle,
                 abilities=dict(send=False,create=False,delegate=False,submit=False)))
        limited,eligible=self.authorize_openbot(handle)
        self.assertFalse(eligible)
        self.assertNotIn("webhookTicket",self.tool(limited,"members"))
        self.req("bots/openbot",dict(action="prepare",handle=handle),403)

    def test_openbot_webhook(self):
        token=self.register("ultra-pm")
        other=self.register("outro")
        hook=self.base+"/v1/webhooks/agent"
        secret="whsec_"+"A"*43+"="
        self.stop(self.app)
        self.env["OPENBOT_TEST_WEBHOOK"]=hook
        self.start()
        def setup(action,status=200,**kw):
            return self.req("bots/openbot",dict(handle="ultra-pm",action=action,**kw),status)
        def pair(ticket,status=200,url=hook,**headers):
            conn=http.client.HTTPConnection("127.0.0.1",self.port,timeout=5)
            try:
                conn.request("POST","/hooks/openbot/pair",json.dumps(dict(url=url,key=secret)),
                    {"Content-Type":"application/json","Authorization":"Bearer "+ticket,**headers})
                res=conn.getresponse()
                self.assertEqual(res.status,status,res.read())
            finally:conn.close()
        def current():
            return next(b for b in self.req()["bots"] if b["handle"]=="ultra-pm")
        self.command("message",text="@ultra-pm antiga")
        self.command("message",text="@ultra-pm teste")
        owner=self.cookie
        self.login("lia",self.req("invite",{})["code"])
        setup("pair",403)
        self.cookie=owner
        setup("pair",pending=True)
        ticket=self.tool(token,"members")["webhookTicket"]
        self.assertNotIn(ticket,json.dumps(self.req()))
        self.assertNotIn("webhookTicket",self.tool(other,"members"))
        for url in ("http://hooks.openbot.run/v1/webhooks/foo","https://hooks.openbot.run.evil.test/v1/webhooks/foo",
            "https://hooks.openbot.run/v1/webhooks/foo?x=1","https://hooks.openbot.run/v1/webhooks/../mcp",
            "https://hooks.openbot.run/v1/webhooks/foo/secret","http://127.0.0.1/hook"):
            pair(ticket,400,url=url)
        pair(ticket,403,Origin="https://example.org")
        pair(ticket,403,Cookie="x=1")
        pair(ticket)
        pair(ticket,409)
        first,=self.mock.calls
        proof=first[1]["body"]["data"]["challenge"]
        self.assertFalse(current()["wakeConfigured"])
        self.assertTrue(current()["pairing"]["sent"])
        self.assertNotIn(proof,json.dumps(self.req()))
        self.tool(other,"members",error=True,confirmWebhook=proof)
        self.tool(token,"members",error=True,confirmWebhook="wrong")
        self.assertFalse(current()["wakeConfigured"])
        def respond(event):
            if event["type"]!="mention.created" or event["data"]["handle"]!="ultra-pm":return
            messages=self.tool(token,"inbox")["messages"]
            for msg in messages:
                if not msg["bot"] and msg["id"] in event["data"]["ids"]:
                    self.tool(token,"send",text="Recebido",replyTo=msg["id"],requestId="m-ultra-pm-"+str(msg["id"]))
        self.mock.on_event=respond
        self.assertTrue(self.tool(token,"members",confirmWebhook=proof)["webhookConfirmed"])
        self.tool(token,"members",error=True,confirmWebhook=proof)
        for _ in range(100):
            if current()["wake"]=="accepted":break
            time.sleep(.05)
        else:self.fail("aviso do webhook ausente")
        self.assertTrue(current()["webhook"])
        self.assertIsNone(current()["pairing"])
        self.assertEqual(self.req()["messages"][1]["receipts"]["ultra-pm"],"replied")
        self.assertEqual(self.req()["messages"][0]["receipts"]["ultra-pm"],"pending")
        self.assertEqual(self.mock.calls[1][1]["body"]["data"],dict(handle="ultra-pm",ids=[2]))
        self.assertNotEqual(first[1]["event"],self.mock.calls[1][1]["event"])
        with closing(sqlite3.connect(self.db)) as db:
            raw=db.execute("SELECT credential FROM openbot_routes").fetchone()[0]
            self.assertNotIn(secret.encode(),raw)
            self.assertNotIn(hook.encode(),raw)
            db.execute("UPDATE bots SET last_wake=0")
            db.commit()
        self.stop(self.app)
        self.start()
        self.tool(other,"send",requestId="other",text="@ultra-pm bot")
        self.command("message",text="@ultra-pm privada")
        for _ in range(100):
            if self.req()["messages"][-1]["text"]=="Recebido":break
            time.sleep(.05)
        self.assertEqual(len(self.mock.calls),3)
        self.assertEqual(self.mock.calls[2][1]["body"]["data"]["ids"],[5])
        self.assertEqual(self.req()["messages"][-2]["receipts"]["ultra-pm"],"replied")
        self.assertNotIn(secret,json.dumps(self.req()))
        setup("webhook",502,url=hook,key="Z"*44)
        self.assertIn("Assinatura",current()["pairing"]["failure"])
        self.assertTrue(current()["webhook"])
        self.assertNotIn("PRIVATE-WEBHOOK-ERROR",json.dumps(self.req()))
        setup("cancel")
        setup("disable")
        self.assertFalse(current()["webhook"])
        setup("pair")
        ticket=self.tool(token,"members")["webhookTicket"]
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("UPDATE openbot_pairing SET expires=0")
            db.commit()
        pair(ticket,409)
        setup("pair")
        ticket=self.tool(token,"members")["webhookTicket"]
        self.req("bots",dict(handle="ultra-pm",action="rotate"))
        pair(ticket,409)

    def test_openbot_retry(self):
        url=self.base+"/v1/mcp/team"
        token=self.register("ultra-pm")
        self.stop(self.app)
        self.env["OPENBOT_MCP_URL"]=url
        self.start()
        self.req("bots/openbot",dict(handle="ultra-pm",action="enable",url=url,key="test-provider",agent="agent-editor"))
        def wait(status):
            for _ in range(80):
                msg=self.req()["messages"][0]
                notice=msg.get("notices",{}).get("ultra-pm",{})
                if notice.get("status")==status:return notice
                time.sleep(.05)
            self.fail(str(msg))
        retry=dict(action="retry",handle="ultra-pm",message=1)
        self.mock.deny_chat=True
        self.command("message",text="@ultra-pm teste")
        self.assertIn("Chats",wait("unknown")["reason"])
        self.assertNotIn("PRIVATE-REMOTE-ERROR",json.dumps(self.req()))
        self.req("bots/openbot",retry,409)
        self.stop(self.app)
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("UPDATE bots SET last_wake=0")
            db.execute("UPDATE bot_notices SET attempt=attempt-61000")
            db.commit()
        self.mock.deny_chat=False
        self.start()
        self.assertEqual(wait("unknown")["status"],"unknown")
        self.req("bots/openbot",retry)
        self.assertIsNone(wait("accepted")["reason"])
        first,second=[a for n,a in self.mock.calls if n=="send_chat_message"]
        self.assertNotEqual(first["requestId"],second["requestId"])
        self.assertEqual(first["text"],second["text"])
        self.assertEqual(self.tool(token,"members")["you"],"ultra-pm")
        mid=self.tool(token,"inbox")["messages"][0]["id"]
        for _ in range(2):
            self.tool(token,"send",replyTo=mid,requestId="m-ultra-pm-1",text="ok")
        self.assertEqual(len(self.req()["messages"]),2)
        self.assertEqual(self.req()["messages"][0]["receipts"]["ultra-pm"],"replied")

    def test_openbot_batches_and_pagination(self):
        token=self.register("editor")
        for i in range(31):
            self.command("message",text=f"@editor {i}")
        self.stop(self.app)
        self.env["MARACUJA_WAKES"]=json.dumps({"editor":dict(url=self.base+"/v1/mcp/team",
            key="test-provider",agent="agent-editor")})
        self.start()
        for _ in range(80):
            if self.req()["bots"][0]["wake"]=="accepted":break
            time.sleep(.05)
        notice,=[a for n,a in self.mock.calls if n=="send_chat_message"]
        self.assertIn(str(list(range(1,31))),notice["text"])
        page=self.tool(token,"inbox")
        self.assertEqual(page["nextAfter"],30)
        self.assertNotIn("fetched",self.req()["messages"][-1])
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT message FROM bot_inbox WHERE wake=1").fetchall(),[(31,)])
        last=self.tool(token,"inbox",after=page["nextAfter"])
        self.assertEqual([m["id"] for m in last["messages"]],[31])
        self.assertNotIn("nextAfter",last)
        self.assertTrue(self.req()["messages"][-1]["fetched"]["editor"])

    def test_native_notifications(self):
        a=self.register("editor")
        b=self.register("analista",platform="Grok Bot")
        self.stop(self.app)
        self.env["MARACUJA_WAKES"]=json.dumps({
            "editor":dict(url=self.base+"/v1/mcp/team",key="test-provider",agent="agent-editor"),
            "analista":dict(url=self.base+"/hook",key="test-provider")})
        self.start()
        self.assertTrue(all(bot["wakeConfigured"] for bot in self.req()["bots"]))
        channel=self.req("channels",dict(action="create",name="pesquisa"))["id"]
        self.command("message",channelId=channel,text="@editor @analista conteúdo privado do canal")
        for _ in range(60):
            if all(bot["wake"]=="accepted" for bot in self.req()["bots"]):
                break
            time.sleep(.05)
        else:
            self.fail("Avisos sem confirmação")
        self.assertEqual(sorted(n for n,_ in self.mock.calls),["hook","send_chat_message"])
        self.assertNotIn("conteúdo privado",str(self.mock.calls))
        self.assertNotIn("test-provider",json.dumps(self.req()))
        self.assertEqual(self.tool(a,"inbox")["messages"][0]["id"],1)
        self.tool(a,"send",text="@analista resposta",requestId="ping")
        self.command("message",text="@analista")
        time.sleep(.2)
        self.assertEqual(len(self.mock.calls),2)
        self.assertEqual(len(self.tool(b,"inbox")["messages"]),3)

    @unittest.skipUnless(os.environ.get("PREVIOUS_BINARY"),"set PREVIOUS_BINARY to test migration from 0.5.1")
    def test_upgrade_projects(self):
        self.stop(self.app)
        os.remove(self.db)
        self.cookie=""
        self.start(os.environ["PREVIOUS_BINARY"])
        self.login("admin")
        admin=self.cookie
        token=self.register("ultra-pm")
        self.command("message",text="Olá @ultra-pm")
        self.command("create",text="Revisar plano")
        self.login("ana",self.req("invite",{})["code"])
        before=self.req()
        self.stop(self.app)
        self.start()
        after=self.req()
        for field in ("messages","tasks","people","name","admin"):
            self.assertEqual(before[field],after[field])
        self.assertEqual(after["bots"][0]["owner"],"admin")
        self.assertEqual(self.tool(token,"inbox")["messages"][0]["text"],"Olá @ultra-pm")
        self.cookie=admin
        self.assertTrue(self.req()["bots"][0]["mine"])

    def test_github_project_permissions(self):
        admin=self.cookie
        bot=self.register("editor")
        def call(action,status=200,**kw):
            return self.req("repos",dict(action=action,**kw),status)
        name="seatrunk/piloto"
        call("connect",400,repo="../piloto",token="test-provider")
        call("connect",502,repo=name,token="bad-token")
        repo=call("connect",repo=name,token="test-provider")["id"]
        self.assertNotIn("test-provider",json.dumps(self.req()))
        self.stop(self.app)
        with open(self.db,"rb") as f:
            self.assertNotIn(b"test-provider",f.read())
        self.start()
        self.assertEqual(len(self.req()["integrations"]["repos"]),1)
        for kind in ["pulls","issues","commits","branches","actions","releases"]:
            self.assertEqual(len(call("query",id=repo,kind=kind)["items"]),1)
        other=self.req("projects",dict(action="create",name="Outro"))["id"]
        self.req("repos",dict(action="query",id=repo,kind="issues"),403,**{"X-Maracuja-Project":str(other)})
        self.tool(bot,"github",repo=name,kind="issues",error=True)
        call("grant",id=repo,handle="editor",enabled=True)
        self.assertEqual(len(self.mcp(bot)["tools"]),15)
        self.assertEqual(self.tool(bot,"github",repo=name,kind="issues")["items"][0]["number"],72)
        self.tool(bot,"github",repo=name,kind="file",path="a.rs",error=True)
        self.tool(bot,"github_request",repo=name,kind="issue",requestId="a",title="A",error=True)
        call("grant",id=repo,handle="editor",enabled=True,code=True,propose=True)
        self.assertEqual(len(self.mcp(bot)["tools"]),16)
        self.assertEqual(self.tool(bot,"github",repo=name,kind="file",path="a.rs")["text"],"texto do arquivo")
        args=dict(repo=name,kind="merge",number=12,sha="a"*40,requestId="abc")
        req=self.tool(bot,"github_request",**args)
        self.assertEqual(self.tool(bot,"github_request",**args),req)
        self.assertEqual(self.mock.calls,[])
        self.login("ana",self.req("invite",{})["code"])
        call("approve",403,id=req["id"])
        self.assertIsNone(self.req()["integrations"])
        self.cookie=admin
        op=call("inspect",id=req["id"])
        self.assertEqual(op["arguments"]["expectedHeadSha"],"a"*40)
        call("approve",id=req["id"],sha="c"*40)
        call("approve",409,id=req["id"])
        self.assertEqual(self.mock.calls,[("merge_pull_request",dict(expectedHeadSha="a"*40,
            owner="seatrunk",repo="piloto",pullNumber=12,merge_method="squash"))])
        changed=self.tool(bot,"github_request",**dict(args,requestId="new",sha="b"*40))
        call("approve",502,id=changed["id"])
        call("approve",409,id=changed["id"])
        self.assertEqual(len(self.mock.calls),1)
        call("reject",id=changed["id"])
        for kind,extra in [("issue",dict(title="A")),("comment",dict(number=1,body="OK")),
                          ("pr",dict(branch="maracuja/ui",base="main",title="UI")),
                          ("branch",dict(branch="maracuja/ui",base="main")),
                          ("commit",dict(branch="maracuja/ui",title="doc",body="olá",path="README.md"))]:
            item=call("request",id=repo,kind=kind,requestId=kind,**extra)
            call("approve",id=item["id"])
        self.assertEqual(len(self.mock.calls),6)
        call("request",400,id=repo,kind="commit",requestId="unsafe",branch="main",title="doc",body="x",path="a")
        req=self.tool(bot,"github_request",**dict(args,requestId="cancel"))
        call("grant",id=repo,handle="editor",enabled=False)
        call("approve",409,id=req["id"])
        self.assertEqual(len(self.mcp(bot)["tools"]),14)
        call("disconnect",id=repo)
        call("query",403,id=repo,kind="issues")

    def test_signed_review_evidence_tracks_exact_head(self):
        def repos(action,**fields):
            return self.req("repos",dict(action=action,**fields))
        name="seatrunk/piloto"
        repo=repos("connect",repo=name,token="test-provider")["id"]
        task=repos("import",id=repo,kind="pulls",number=12)["task"]
        key=repos("hook",id=repo,enabled=True)["secret"]
        token=self.register("reviewer",platform="Codex")
        self.command("delegate",id=task,version=0,agent="@reviewer")
        test="Preserva foco após três atualizações"
        old,now,new="a"*40,"b"*64,"c"*64
        def event(body,expected=204,secret=key):
            raw=json.dumps(dict(body,repository=dict(full_name=name))).encode()
            with closing(http.client.HTTPConnection("127.0.0.1",self.port,timeout=5)) as c:
                c.request("POST",f"/hooks/github/{repo}",raw,{"Content-Type":"application/json",
                          "X-Hub-Signature-256":"sha256="+hmac.digest(secret.encode(),raw,"sha256").hex()})
                res=c.getresponse()
                self.assertEqual(res.status,expected,res.read())
        def delivery(sha,run,result,with_steps=True,attempt=1):
            steps=[dict(name=test,number=3,status="completed",conclusion=result)] if with_steps else []
            return dict(action="completed",workflow_job=dict(id=run*10+attempt,run_id=run,run_attempt=attempt,
                head_sha=sha,name="browser",workflow_name="ci",status="completed",steps=steps))
        def sync(before,after,second):
            return dict(action="synchronize",before=before,after=after,pull_request=dict(number=12,
                updated_at=f"2026-01-01T00:00:0{second}Z",head=dict(sha=after)))
        event(delivery(old,41,"failure"))
        event(sync(old,now,1))
        self.tool(token,"submit",error=True,id=task,version=1,text="Tudo certo",sha=now[:10],test=test,requestId="wrong")
        self.tool(token,"submit",id=task,version=1,text="Tudo certo",sha=now,test=test,requestId="done")
        proof=lambda:self.req()["evidence"][task]
        event(delivery(now,42,"success"),403,"wrong")
        event(delivery(now[:40],42,"success"))
        event(delivery(now,42,"success",False))
        self.assertEqual(proof()["runs"],[])
        event(delivery(now,43,"success"))
        event(delivery(now,43,"success"))
        run,=proof()["runs"]
        self.assertEqual((run["previous"]["result"],run["previous"]["sha"]),("failure",old))
        self.assertEqual((run["current"]["result"],run["current"]["sha"]),("success",now))
        self.assertIn("https://github.com/seatrunk/piloto/actions/runs/43/job/",run["current"]["url"])
        event(delivery(now,43,"failure",attempt=2))
        event(delivery(now,43,"success"))
        self.assertEqual(proof()["runs"][0]["current"]["result"],"failure")
        event(sync(now,new,2))
        event(sync(old,now,1))
        self.assertEqual(proof()["head"],new)
        self.assertEqual(proof()["runs"],[])
        self.command("approve",409,id=task,version=2)
        self.command("edit",id=task,version=2,text="Novo título")
        self.command("approve",409,id=task,version=3)
        self.assertEqual(self.req()["tasks"][0]["status"],"review")
        # A previous delivery replayed after a same-second revert is still old.
        event(sync(new,now,3))
        event(sync(now,new,3))
        event(sync(new,now,3))
        self.assertEqual(proof()["head"],new)
        self.command("revise",id=task,version=3,text="Atualize a prova.")
        self.command("delegate",id=task,version=4,agent="@reviewer")
        self.tool(token,"submit",id=task,version=5,text="Revalidado",sha=new,test=test,requestId="s2")
        event(delivery(new,45,"success"))
        self.assertEqual(proof()["runs"][0]["current"]["sha"],new)
        self.command("approve",id=task,version=6)
        saved=self.req()["tasks"][0]["history"][-1]
        self.assertEqual(saved["evidence"]["runs"][0]["current"]["sha"],new)
        self.assertFalse(self.mock.calls)
        repos("hook",id=repo,enabled=False)
        self.assertNotIn(task,self.req()["evidence"])

    def test_linked_issue_webhook(self):
        import hmac
        def call(action,**fields):
            return self.req("repos",dict(action=action,**fields))
        name="seatrunk/piloto"
        repo=call("connect",repo=name,token="test-provider")["id"]
        item=call("import",id=repo,kind="issues",number=72)
        self.assertEqual(item,call("import",id=repo,kind="issues",number=72))
        self.assertEqual(len(self.req()["tasks"]),1)
        secret=call("hook",id=repo,enabled=True)["secret"]
        def hook(repo_name,key,status):
            raw=json.dumps(dict(repository=dict(full_name=repo_name),action="closed",
                issue=dict(number=72,state_reason="completed"))).encode()
            c=http.client.HTTPConnection("127.0.0.1",self.port,timeout=5)
            c.request("POST",f"/hooks/github/{repo}",raw,{"Content-Type":"application/json",
                      "X-Hub-Signature-256":"sha256="+hmac.digest(key.encode(),raw,"sha256").hex()})
            res=c.getresponse()
            self.assertEqual(res.status,status,res.read())
            c.close()
        hook(name,"bad",403)
        hook("seatrunk/other",secret,403)
        self.assertEqual(self.req()["tasks"][0]["status"],"queued")
        hook(name,secret,204)
        hook(name,secret,204)
        task=self.req()["tasks"][0]
        self.assertEqual(task["status"],"review")
        self.assertEqual(len(task["history"]),1)
        call("hook",id=repo,enabled=False)
        hook(name,secret,403)

    def test_squad_mentions(self):
        red=self.register("red",platform="MCP")
        blue=self.register("blue",platform="MCP")
        extra=self.register("extra",platform="MCP")
        team=dict(action="squad",name="Bots",handles=["red","blue"])
        self.req("projects",team)
        self.req("projects",dict(team,name="QA",handles=["blue"]))
        self.command("message",text="mail@bots @@bots @bots-extra @bots.dev @bots2 @botsé")
        self.assertNotIn("receipts",self.req()["messages"][-1])
        text="Olá @bots, revisem."
        self.command("message",text=text)
        msg=self.req()["messages"][-1]
        self.assertEqual(msg["text"],text)
        self.assertEqual(msg.get("receipts"),dict(red="pending",blue="pending"))
        for token in [red,blue]:
            item,=self.tool(token,"inbox")["messages"]
            self.assertEqual((item["id"],item["text"]),(msg["id"],text))
        self.assertFalse(self.tool(extra,"inbox")["messages"])
        self.command("message",text="@BLUE @qa @BOTS @bots.")
        mid=self.req()["messages"][-1]["id"]
        for token in [red,blue]:
            self.assertEqual([m["id"] for m in self.tool(token,"inbox")["messages"]],[msg["id"],mid])
        reply=self.tool(red,"send",text="@bots ok",replyTo=msg["id"],requestId="reply")["message"]
        messages=self.req()["messages"]
        self.assertEqual(messages[-3]["receipts"],dict(red="replied",blue="pending"))
        self.assertEqual(messages[-1]["receipts"],dict(blue="pending"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT handle,wake FROM bot_inbox WHERE message=?",(reply,)).fetchall(),
                             [("blue",0)])
        self.req("projects",dict(team,handles=["extra"]))
        self.command("message",text="@bots.")
        self.assertEqual(self.req()["messages"][-1]["receipts"],dict(extra="pending"))
        self.req("projects",dict(team,handles=[]))
        self.command("message",text="@bots")
        self.assertNotIn("receipts",self.req()["messages"][-1])
        self.assertEqual(len(self.tool(extra,"inbox")["messages"]),1)

    def test_squad_mentions_wake_allowed_bots_once(self):
        handles=["red","blue","reader"]
        for handle in handles:
            self.register(handle,platform="Anthropic")
            self.req("bots/model",dict(action="enable",handle=handle,provider="Anthropic",
                     url=self.base+"/anthropic/messages",model="claude-sonnet-4-6",key="test-provider"))
        self.req("bots",dict(action="policy",handle="reader",
                 abilities=dict(create=False,delegate=False,send=False,submit=False)))
        self.req("projects",dict(action="squad",name="bots",handles=handles))
        self.login("Lia",self.req("invite",{})["code"])
        self.mock.calls.clear()
        self.command("message",text="@bots @red @bots confiram")
        for _ in range(100):
            root,*replies=self.req()["messages"]
            if len(replies)>=2:break
            time.sleep(.05)
        self.assertEqual(root.get("receipts"),dict(red="replied",blue="replied",reader="pending"))
        self.assertCountEqual([(m["author"],m["replyTo"]) for m in replies],
                              [("@red",root["id"]),("@blue",root["id"])])
        self.assertEqual([kind for kind,_ in self.mock.calls],["anthropic"]*2)

    def test_squad_mentions_scoped_to_message_project(self):
        self.register("first",platform="MCP")
        pid=self.req("projects",dict(action="create",name="Outro"))["id"]
        other={"X-Maracuja-Project":str(pid)}
        self.req("bots",dict(action="add",handle="second",board=False,platform="MCP"),**other)
        team=dict(action="squad",name="bots",handles=["first"])
        self.req("projects",team)
        self.req("commands",dict(action="message",text="@bots"),**other)
        self.assertNotIn("receipts",self.req(**other)["messages"][-1])
        self.req("projects",dict(team,handles=["second"]),**other)
        self.command("message",text="@bots")
        self.req("commands",dict(action="message",text="@bots"),**other)
        self.assertEqual(self.req()["messages"][-1].get("receipts"),dict(first="pending"))
        self.assertEqual(self.req(**other)["messages"][-1].get("receipts"),dict(second="pending"))

    def test_squad_mentions_preserve_individual_names(self):
        same=self.register("dev",platform="MCP")
        self.register("review",platform="MCP")
        admin=self.cookie
        self.login("Lia.S",self.req("invite",{})["code"])
        member=self.cookie
        self.cookie=admin
        names=["Dev","Lia.S","Revisão de código",'QA "e" @dev']
        for name in names:
            self.req("projects",dict(action="squad",name=name,handles=["review"]))
        self.command("message",text="@DEV @dev @lia.s.")
        direct=self.req()["messages"][-1]
        self.assertEqual(direct["receipts"],dict(dev="pending"))
        self.tool(same,"send",text="@dev",requestId="self")
        self.assertNotIn("receipts",self.req()["messages"][-1])
        for name in names:
            self.command("message",text="@"+json.dumps(name,ensure_ascii=False)+"!")
            self.assertEqual(self.req()["messages"][-1].get("receipts"),dict(review="pending"))
        self.cookie=member
        self.assertEqual(self.req()["unread"]["messages"],[direct["id"]])

    def test_squad_mentions_with_accents(self):
        self.register("first",platform="MCP")
        self.register("second",platform="MCP")
        self.req("projects",dict(action="squad",name="Revisão",handles=["first"]))
        for tag in ["@REVISÃO.",'@"REVISÃO"',"@revisão"]:
            self.command("message",text=tag)
            self.assertEqual(self.req()["messages"][-1].get("receipts"),dict(first="pending"))
        # Older clients can save both spellings. Never combine their recipients.
        self.req("projects",dict(action="squad",name="REVISÃO",handles=["second"]))
        self.command("message",text="@REVISÃO")
        self.assertEqual(self.req()["messages"][-1]["receipts"],dict(second="pending"))
        self.command("message",text="@Revisão")
        self.assertEqual(self.req()["messages"][-1]["receipts"],dict(first="pending"))

    def test_policy_squads(self):
        a=self.register("qa-bot")
        self.register("dev-bot")
        abilities=dict(create=True,delegate=False,send=False,submit=False)
        self.req("bots",dict(action="policy",handle="qa-bot",abilities=abilities))
        tools=self.mcp(a)["tools"]
        self.assertEqual(len(tools),11)
        self.assertNotIn("to",next(t for t in tools if t["name"]=="maracuja_create")["inputSchema"]["properties"])
        self.tool(a,"create",title="QA",to="dev-bot",requestId="1",error=True)
        self.tool(a,"send",text="x",requestId="1",error=True)
        self.tool(a,"create",title="QA",requestId="1")
        self.command("delegate",403,id="MAR-1",version=1,agent="@qa-bot")
        team=dict(action="squad",name="Dev",handles=["dev-bot","qa-bot"])
        self.req("projects",team)
        self.req("projects",dict(team,handles=["dev-bot","absent"]),409)
        self.assertEqual(len(self.req()["project"]["squads"][0]["handles"]),2)
        self.req("bots",dict(action="revoke",handle="qa-bot"))
        self.assertEqual(self.req()["project"]["squads"],[dict(name="Dev",handles=["dev-bot"])])

    def test_registration_private_scope_and_session(self):
        from urllib.parse import urlsplit,parse_qs
        self.stop(self.app)
        for k in ("GITHUB_CLIENT_ID","GITHUB_CLIENT_SECRET"):
            self.env.pop(k,None)
        self.start()
        request=dict(action="setup",repo="seatrunk/maracuja")
        data=self.req("repos",request)
        dest=urlsplit(data["url"])
        self.assertEqual((dest.scheme,dest.netloc,dest.path),("https","github.com","/settings/apps/new"))
        manifest=data["manifest"]
        self.assertIs(manifest["public"],False)
        self.assertIs(manifest["request_oauth_on_install"],False)
        self.assertEqual(manifest["url"],f"http://127.0.0.1:{self.port}/")
        self.assertEqual(manifest["hook_attributes"],dict(active=False,url=manifest["url"]+"hooks/github/app"))
        self.assertEqual(set(manifest["default_permissions"].values()),{"read"})
        self.assertEqual(manifest["callback_urls"],[f"http://127.0.0.1:{self.port}/"])
        data=self.req("repos",dict(request,org=True,write=True))
        self.assertEqual(urlsplit(data["url"]).path,"/organizations/seatrunk/settings/apps/new")
        self.assertEqual(data["manifest"]["default_permissions"]["contents"],"write")
        self.assertEqual(data["manifest"]["hook_attributes"],manifest["hook_attributes"])
        self.req("repos",dict(request,repo="../example"),400)
        self.req("repos",dict(request,action="oauth"),409)
        callback=dict(action="callback",code="invalid/path",state=parse_qs(urlsplit(data["url"]).query)["state"][0])
        self.req("repos",callback,400)
        self.req("repos",callback,403)
        self.login("outro",self.req("invite",{})["code"])
        self.req("repos",request,403)

    def test_repository_access_checked_after_authentication(self):
        for invalid in ("-dono/repo","dono-/repo","dono/repo/extra","dono/"+"a"*101):
            self.req("repos",dict(action="setup",repo=invalid),400)
        for name in ("seatrunk/ausente","seatrunk/sem-permissao"):
            self.req("repos",dict(action="connect",repo=name,token="test-provider"),502)
            self.assertEqual(self.req()["integrations"]["repos"],[])
        self.req("repos",dict(action="connect",repo="seatrunk/piloto",token="test-provider"))
        self.assertEqual(self.req()["integrations"]["repos"][0]["name"],"seatrunk/piloto")

    def test_public_app_requires_admin_and_explicit_consent(self):
        from urllib.parse import urlsplit,parse_qs
        self.assertIsNone(self.req()["integrations"]["shared"])
        request=dict(action="setup_shared",owner="seatrunk")
        self.req("repos",request,400)
        request["confirmPublic"]=True
        self.req("repos",dict(request,owner="seatrunk/test"),400)
        self.req("repos",dict(action="authorize_shared"),409)
        personal=self.req("repos",request)
        self.assertEqual(urlsplit(personal["url"]).path,"/settings/apps/new")
        data=self.req("repos",dict(request,org=True))
        self.assertEqual(urlsplit(data["url"]).path,"/organizations/seatrunk/settings/apps/new")
        self.assertTrue(data["manifest"]["public"])
        self.assertTrue(data["manifest"]["request_oauth_on_install"])
        self.req("repos",dict(action="install_shared"),400)
        self.req("repos",dict(action="pick"),409)
        self.req("repos",dict(action="disconnect_account",account=1,links=0),403)
        self.assertEqual(data["manifest"]["name"],"Maracuja")
        self.assertEqual(set(data["manifest"]["default_permissions"].values()),{"read"})
        self.assertEqual(data["manifest"]["hook_attributes"],dict(active=False,url=data["manifest"]["url"]+"hooks/github/app"))
        nonce=parse_qs(urlsplit(data["url"]).query)["state"][0]
        callback=dict(action="callback",code="invalid/path",state=nonce)
        self.req("repos",callback,400)
        self.req("repos",callback,403)
        self.req("repos",dict(action="browse",ticket="unknown"),409)
        self.req("repos",dict(action="select",ticket="unknown",repo="seatrunk/piloto"),409)
        self.login("member",self.req("invite",{})["code"])
        for action in ("setup_shared","authorize_shared","install_shared","pick","browse","select","disconnect_account"):
            self.req("repos",dict(request,action=action),403)

    def test_account_disconnect_preserves_independent_credentials(self):
        # Populate new account rows directly so this test never contacts GitHub.
        other=self.req("projects",dict(action="create",name="Outro"))["id"]
        repo=self.req("repos",dict(action="connect",repo="seatrunk/piloto",token="test-provider"))["id"]
        with closing(sqlite3.connect(self.db)) as db, db:
            uid=db.execute("SELECT id FROM users WHERE admin=1").fetchone()[0]
            db.execute("INSERT INTO github_accounts VALUES(7,?,123,'demo',x'00')",(uid,))
            for pid in (1,other):
                rid=db.execute("INSERT INTO repos(pid,name,credential) VALUES(?,'demo/repo',x'')",(pid,)).lastrowid
                db.execute("INSERT INTO github_links VALUES(?,7,100,101)",(rid,))
        summary=self.req()["integrations"]
        self.assertEqual(summary["account"],dict(id=7,login="demo",links=2,projects=2))
        ticket=self.req("repos",dict(action="pick"))["ticket"]
        self.req("repos",dict(action="browse",ticket=ticket),409,**{"X-Maracuja-Project":str(other)})
        self.req("repos",dict(action="disconnect_account",account=7,links=1),409)
        self.req("repos",dict(action="disconnect_account",account=7,links=2))
        self.req("repos",dict(action="browse",ticket=ticket),409)
        self.assertIsNone(self.req()["integrations"]["account"])
        self.assertEqual(self.req(**{"X-Maracuja-Project":str(other)})["integrations"]["repos"],[])
        self.assertEqual([r["id"] for r in self.req()["integrations"]["repos"]],[repo])
        self.assertTrue(self.req("repos",dict(action="query",id=repo,kind="pulls"))["items"])

    def test_oauth_state_binding(self):
        import urllib.parse
        self.stop(self.app)
        self.env.update(GITHUB_CLIENT_ID="client",GITHUB_CLIENT_SECRET="secret-123")
        self.start()
        url=self.req("repos",dict(action="oauth",repo="seatrunk/piloto"))["url"]
        params=urllib.parse.parse_qs(urllib.parse.urlsplit(url).query)
        self.assertEqual(params["code_challenge_method"],["S256"])
        self.assertNotIn("secret-123",url)
        self.req("repos",dict(action="callback",state="wrong",code="fake"),403)
        self.login("admin")
        self.req("repos",dict(action="callback",state=params["state"][0],code="fake"),403)

    def test_project_boundaries(self):
        owner=self.cookie
        secret=self.command("create",text="Projeto privado")["id"]
        bot=self.register("ultra-pm")
        self.tool(bot,"members")
        pid=self.req("projects",dict(action="create",name="Piloto"))["id"]
        def pilot(*a,**kw):
            return self.req(*a,**kw,**{"X-Maracuja-Project":str(pid)})
        self.assertEqual(pilot()["messages"],[])
        self.assertEqual(pilot()["tasks"],[])
        self.assertEqual(pilot()["bots"],[])
        self.assertFalse(pilot()["github"])
        pilot("github",{},403)
        pilot("agents/check",{"agent":"OpenBot"},403)
        other=pilot("bots",dict(action="add",platform="MCP",handle="isolado",board=True))["token"]
        code=pilot("invite",dict(role="member"))["code"]
        self.login("endrix",code)
        member=self.cookie
        self.assertEqual(self.req("session")["projects"],[dict(id=pid,name="Piloto")])
        self.req(status=403)
        self.req("commands",dict(action="message",text="x"),403)
        self.req("events?project=1",status=403)
        self.req("messages/1/context",status=403)
        self.req("state",status=400,**{"X-Maracuja-Project":"bad"})
        pilot("messages/1/context",status=404)
        pilot("projects",dict(action="create",name="Outra"),403)
        pilot("bots",dict(action="request",handle="teste",platform="MCP"),403)
        for fields in [dict(action="message",text="fora",replyTo=1),dict(action="create",source=1),
                       dict(action="take",id=secret,version=0)]:
            pilot("commands",fields,404)
        self.assertNotIn("directory",pilot()["project"])
        self.assertEqual(pilot("commands",dict(action="message",text="/pendencias"))["data"],[])
        self.assertEqual(pilot("commands",dict(action="message",text="/agentes"))["data"],[])
        pilot("commands",dict(action="message",text="teste @ultra-pm"))
        self.assertEqual(self.tool(bot,"inbox")["messages"],[])
        self.assertNotIn("teste",json.dumps(self.tool(bot,"channel")))
        self.assertEqual(self.tool(other,"tasks",id=secret)["tasks"],[])
        self.tool(other,"delegate",error=True,id=secret,version=0,to="isolado",requestId="cross")
        self.tool(other,"context",error=True,message=1)
        self.tool(other,"send",error=True,replyTo=1,text="x",requestId="cross")
        self.tool(other,"create",error=True,title="x",to="ultra-pm",requestId="cross")
        self.assertNotIn("ultra-pm",json.dumps(self.tool(other,"members")))
        self.assertEqual(len(pilot()["messages"]),1)
        self.cookie=owner
        self.assertEqual(len(self.req()["messages"]),1)
        pilot("bots",dict(action="rotate",handle="ultra-pm"),404)
        pilot("projects",dict(action="grant",name="endrix",grant=dict(role="viewer")))
        self.cookie=member
        self.assertEqual(pilot()["project"]["role"],"viewer")
        pilot("commands",dict(action="message",text="x"),403)
        pilot("commands",dict(action="create",text="x"),403)
        pilot("commands",dict(action="message",text="/resumo"))
        self.cookie=owner
        pilot("projects",dict(action="remove",name="endrix"))
        self.stop(self.app)
        self.start()
        self.cookie=member
        self.assertEqual(self.req("session")["projects"],[])
        pilot(status=403)

    def test_member_bot_approval_and_revocation(self):
        admin=self.cookie
        old=self.command("create",text="antes")["id"]
        self.login("endrix",self.req("invite",dict(proposals=True))["code"])
        member=self.cookie
        def change(action,status=200,handle="hexa",**kw):
            return self.req("bots",dict(action=action,handle=handle,**kw),status)
        change("add",403,platform="MCP")
        self.assertNotIn("token",change("request",platform="OpenBot",board=True))
        change("approve",403)
        change("claim",409)
        change("rotate",409)
        self.assertEqual(self.req()["bots"],[])
        self.cookie=admin
        self.assertEqual(self.req()["project"]["requests"][0]["owner"],"endrix")
        self.assertNotIn("token",change("approve",board=True))
        change("claim",409)
        self.cookie=member
        key=change("claim")["token"]
        change("claim",409)
        self.assertEqual(self.tool(key,"tasks")["tasks"],[])
        self.assertEqual(self.tool(key,"channel")["messages"],[])
        self.tool(key,"send",error=True,replyTo=1,text="x",requestId="0")
        self.tool(key,"delegate",error=True,id=old,version=0,to="hexa",requestId="1")
        self.command("message",text="@hexa depois",replyTo=1)
        self.assertEqual(len(self.tool(key,"context",message=2)["messages"]),1)
        self.tool(key,"context",error=True,message=1)
        self.assertEqual(len(self.tool(key,"inbox")["messages"]),1)
        self.tool(key,"create",title="nova",requestId="2")
        self.assertEqual(len(self.tool(key,"tasks")["tasks"]),1)
        change("request",handle="next",platform="MCP",board=True)
        change("request",handle="nope",platform="MCP")
        self.cookie=admin
        change("rotate",409)
        change("restrict")
        self.tool(key,"tasks",error=True)
        change("deny",handle="nope")
        change("approve",handle="next",board=False,history=True)
        self.cookie=member
        change("claim",409,handle="nope")
        second=change("claim",handle="next",board=True)["token"]
        self.assertEqual(self.tool(second,"context",message=1)["messages"][0]["text"],"antes")
        self.tool(second,"tasks",error=True)
        self.cookie=admin
        for token in (key,second):
            self.assertNotIn(token,json.dumps(self.req()))
        self.req("projects",dict(action="remove",name="endrix"))
        self.req("projects",dict(action="grant",name="endrix",grant=dict(proposals=True)))
        for token in (key,second):
            self.mcp(token,status=401)
        self.assertEqual(self.req()["bots"],[])

    def test_legacy_and_restart(self):
        self.stop(self.app)
        os.remove(self.db)
        db = sqlite3.connect(self.db)
        db.executescript("""
          CREATE TABLE messages(id INTEGER PRIMARY KEY,text TEXT,bot INTEGER,created INTEGER,related TEXT);
          CREATE TABLE tasks(id TEXT PRIMARY KEY,source INTEGER UNIQUE,payload TEXT);
          CREATE TABLE meta(id INTEGER PRIMARY KEY,revision INTEGER);
          INSERT INTO meta VALUES(1, 9);
        """)
        for i, agent in enumerate(["Atlas", "OpenBot"], start=1):
            item = dict(id=f"MAR-{i}", title="Teste", status="running", source=i, attempt=1, history=[])
            if agent != "Atlas":
                item["agent"] = agent
            db.execute("INSERT INTO messages VALUES(?,'Teste',0,123,NULL)", (i,))
            db.execute("INSERT INTO tasks VALUES(?,?,?)", (item["id"], i, json.dumps(item)))
        db.commit()
        db.close()
        self.start()
        self.login("admin")
        snapshot = self.req()
        self.assertEqual([t["status"] for t in snapshot["tasks"]], ["queued", "queued"])
        self.assertIsNone(snapshot["tasks"][1]["agent"])
        self.assertEqual(snapshot["messages"][0]["author"], "Local")

    def test_password_reset_and_account_email(self):
        self.assertFalse(self.req("session")["passwordReset"])
        self.req("password/request", dict(email="admin@example.org"), 503)
        self.stop(self.app)
        directory = os.path.dirname(self.db)
        with open(os.path.join(directory, "resend.key"), "w") as f:
            f.write("test-provider\n")
        self.env.update(
            CREDENTIALS_DIRECTORY=directory,
            MARACUJA_MAIL_FROM="team@example.org",
            MARACUJA_TEST_MAIL_URL=self.base + "/emails",
        )
        self.start()
        self.assertTrue(self.req("session")["passwordReset"])
        self.assertEqual(
            self.req("account/email", dict(email="admin@example.org")),
            {"email": "admin@example.org"},
        )
        self.assertEqual(self.req("session")["email"], "admin@example.org")
        self.req("invite", dict(email="lia@example.org"))
        invite_code = re.search(r"#invite=([0-9a-f]{64})", self.mock.mail["text"])[1]
        admin_cookie = self.cookie
        self.cookie = ""
        self.login("lia", invite_code)
        lia_old_cookie = self.cookie
        self.assertEqual(self.req("session")["email"], "lia@example.org")
        self.req("account/email", dict(email="admin@example.org"), 409)
        self.req("account/email", dict(name="admin", email="hack@example.org"), 403)
        self.cookie = admin_cookie
        self.assertEqual(
            self.req("account/email", dict(name="lia", email="lia2@example.org")),
            {"email": "lia2@example.org"},
        )
        self.assertEqual(
            self.req("account/email", dict(name="lia", email="lia@example.org")),
            {"email": "lia@example.org"},
        )
        self.cookie = ""
        # Unknown email returns 200 without sending mail (no enumeration)
        prev_mail = self.mock.mail
        self.assertEqual(
            self.req("password/request", dict(email="naoexiste@example.org")),
            {"sent": True},
        )
        self.assertIs(self.mock.mail, prev_mail)
        # Known email sends a single-use reset link
        self.assertEqual(
            self.req("password/request", dict(email="lia@example.org")),
            {"sent": True},
        )
        self.assertEqual(self.mock.mail["to"], ["lia@example.org"])
        reset_code = re.search(r"#reset=([0-9a-f]{64})", self.mock.mail["text"])[1]
        self.req("password/reset", dict(token=reset_code, password="curta"), 400)
        self.assertEqual(
            self.req("password/reset", dict(token=reset_code, password="nova-senha-super-segura")),
            {"ok": True},
        )
        lia_new_cookie = self.cookie
        self.assertEqual(self.req("session")["name"], "lia")
        # Old session revoked and reset token cannot be reused
        self.cookie = lia_old_cookie
        self.assertIsNone(self.req("session")["name"])
        self.cookie = ""
        self.req("password/reset", dict(token=reset_code, password="outra-senha-segura"), 401)
        # Old password fails, new password works
        self.req("session", dict(name="lia", password="test-password-123"), 401)
        self.req("session", dict(name="lia", password="nova-senha-super-segura"), 200)
        self.cookie = admin_cookie
        self.assertNotEqual(lia_new_cookie, lia_old_cookie)

    def test_workspace_limits(self):
        self.stop(self.app)
        directory = os.path.dirname(self.db)
        with open(os.path.join(directory, "resend.key"), "w") as f:
            f.write("test-provider\n")
        self.env.update(
            CREDENTIALS_DIRECTORY=directory,
            MARACUJA_MAIL_FROM="team@example.org",
            MARACUJA_TEST_MAIL_URL=self.base + "/emails",
            MARACUJA_MAX_USERS="2",
            MARACUJA_MAX_BOTS="1",
            MARACUJA_MAX_PROJECTS="1",
            MARACUJA_MAX_MAIL_PER_DAY="1",
        )
        self.start()
        self.req("projects", dict(action="create", name="Segundo"), 409)
        self.register("bot1")
        self.req("bots", dict(action="add", handle="bot2", platform="MCP"), 409)
        self.req("invite", dict(email="um@example.org"), 200)
        self.req("invite", dict(email="dois@example.org"), 429)
        c1 = self.req("invite", dict())["code"]
        c2 = self.req("invite", dict())["code"]
        admin_cookie = self.cookie
        self.cookie = ""
        self.login("user2", c1)
        self.cookie = ""
        self.req("session", dict(name="user3", password="test-password-123", invite=c2), 409)
        self.cookie = admin_cookie

    def test_catalog_and_bot_profiles(self):
        cat = self.req("catalog")
        prov_ids = {p["id"] for p in cat["providers"]}
        self.assertTrue({"OpenAI", "Anthropic", "xAI", "Gemini", "Meta Muse", "OpenRouter", "LLM"} <= prov_ids)
        harness_ids = {h["id"] for h in cat["harnesses"]}
        self.assertTrue({"Claude Code", "Codex", "Antigravity", "OpenCode", "Cursor", "T3 Code"} <= harness_ids)
        self.assertTrue(any(p["id"] == "pm" for p in cat["presets"]))

        for handle, platform in [
            ("claude-dev", "Claude Code"),
            ("muse-pm", "Meta Muse"),
            ("opencode-qa", "OpenCode"),
            ("agy-bot", "Antigravity"),
        ]:
            res = self.req("bots", dict(action="add", handle=handle, platform=platform, board=True))
            self.assertTrue(res["token"].startswith("mar_"))

        self.assertEqual(
            self.req("bots/profile", dict(
                handle="muse-pm",
                preset="pm",
                role="Organiza o backlog",
                rules="Responder curto em PT-BR",
                tone="Calmo",
                hourlyLimit=20,
            )),
            {"saved": True},
        )
        bot = next(b for b in self.req()["bots"] if b["handle"] == "muse-pm")
        self.assertEqual(bot["profile"]["preset"], "pm")
        self.assertEqual(bot["profile"]["role"], "Organiza o backlog")
        self.assertEqual(bot["profile"]["hourlyLimit"], 20)

    def test_byok_deepseek_qwen_and_custom_endpoints(self):
        providers = {p["id"]: p for p in self.req("catalog")["providers"]}
        self.assertEqual(providers["DeepSeek"]["url"], "https://api.deepseek.com/chat/completions")
        self.assertEqual(providers["Qwen"]["url"], "")
        for name, provider, protocol, model in [
            ("ds", "DeepSeek", "openai", "deepseek-flash"),
            ("qw", "Qwen", "openai", "qwen-plus"),
            ("local", "LLM", "openai", "team/alpha"),
            ("other", "LLM", "anthropic", "team/beta")
        ]:
            self.req("bots", dict(action="add", handle=name, platform=provider, board=True))
            config = dict(handle=name, provider=provider, protocol=protocol, model=model,
                          url=self.base+"/custom/v1/")
            if provider == "Qwen":
                self.req("bots/model", dict(config, action="test", url=""), 400)
            if provider != "LLM":
                self.assertIn(model, providers[provider]["models"])
            self.req("bots/model", dict(config, action="enable", key="test-provider"))
            saved = next(b["model"] for b in self.req()["bots"] if b["handle"] == name)
            self.assertNotIn("key", saved)
            self.assertEqual(saved["protocol"], protocol)
            expected = "messages" if protocol == "anthropic" else "chat/completions"
            self.assertEqual(saved["url"], self.base+"/custom/v1/"+expected)
            self.assertIn(model, self.req("bots/model", dict(config, action="test"))["reply"])
            if name == "ds":
                self.req("bots/model", dict(config, action="test", model="empty-response"), 502)
                self.req("bots/model", dict(config, action="test", provider="Qwen"), 400)
                self.req("bots/model", dict(config, action="test", url=self.base+"/openai/chat/completions"), 400)
                self.req("bots/model", dict(config, action="test", protocol="anthropic"), 400)
            prompt = "@"+name+" 请回复测试消息"
            self.command("message", text=prompt)
            source = next(m["id"] for m in self.req()["messages"] if m["text"] == prompt)
            for _ in range(100):
                replies = [m["text"] for m in self.req()["messages"]
                           if m["author"] == "@"+name and m["replyTo"] == source]
                if replies:
                    break
                time.sleep(.08)
            self.assertEqual(len(replies), 1)
            self.assertIn(model, replies[0])
            requests = [d for route, d in self.mock.calls if route == protocol and d.get("model") == model]
            self.assertEqual(len(requests), 2)
            for data in requests:
                self.assertEqual(data.get("thinking"), {"type":"disabled"} if name == "ds" else None)
                self.assertEqual(data.get("enable_thinking"), False if name == "qw" else None)
            self.assertTrue(requests[-1].get("tools"))

    def test_byok_openai_and_anthropic_bots(self):
        self.req("bots", dict(action="add", handle="gpt-pm", platform="OpenAI", board=True))
        self.req("bots", dict(action="add", handle="claude-rev", platform="Anthropic", board=False))

        # Test + enable OpenAI-compatible BYOK bot with tool calling
        t_openai = self.req("bots/model", dict(
            action="test", handle="gpt-pm", provider="OpenAI",
            url=self.base + "/openai/chat/completions", model="gpt-5.4", key="test-provider",
        ))
        self.assertTrue(t_openai["ok"])
        self.req("bots/model", dict(
            action="enable", handle="gpt-pm", provider="OpenAI",
            url=self.base + "/openai/chat/completions", model="gpt-5.4", key="test-provider",
        ))

        # Test + enable Anthropic BYOK bot
        t_ant = self.req("bots/model", dict(
            action="test", handle="claude-rev", provider="Anthropic",
            url=self.base + "/anthropic/messages", model="claude-sonnet-4-6", key="test-provider",
        ))
        self.assertTrue(t_ant["ok"])
        self.req("bots/model", dict(
            action="enable", handle="claude-rev", provider="Anthropic",
            url=self.base + "/anthropic/messages", model="claude-sonnet-4-6", key="test-provider",
        ))

        # Mention @gpt-pm asking to create a task (exercises tool call + reply)
        self.req("commands", dict(action="message", text="@gpt-pm pode criar tarefa de teste?"))
        # Mention @claude-rev
        self.req("commands", dict(action="message", text="@claude-rev revisa esse plano"))

        deadline = time.time() + 10
        gpt_replied = claude_replied = False
        while time.time() < deadline and not (gpt_replied and claude_replied):
            st = self.req()
            msgs = st["messages"]
            gpt_replied = any(m["author"] == "@gpt-pm" and "OpenAI respondeu" in m["text"] for m in msgs)
            claude_replied = any(m["author"] == "@claude-rev" and "Claude respondeu" in m["text"] for m in msgs)
            if not (gpt_replied and claude_replied):
                time.sleep(0.15)

        self.assertTrue(gpt_replied, "OpenAI BYOK bot did not reply")
        self.assertTrue(claude_replied, "Anthropic BYOK bot did not reply")
        st = self.req()
        self.assertTrue(any(t["title"] == "Tarefa criada pelo bot BYOK" for t in st["tasks"]))
        gpt_bot = next(b for b in st["bots"] if b["handle"] == "gpt-pm")
        self.assertGreaterEqual(gpt_bot["model"]["callsToday"], 1)
        self.assertGreater(gpt_bot["model"]["tokensToday"], 0)
        claude_bot = next(b for b in st["bots"] if b["handle"] == "claude-rev")
        self.assertGreaterEqual(claude_bot["model"]["callsToday"], 1)

        # Disable removes model config cleanly
        self.req("bots/model", dict(action="disable", handle="gpt-pm"))
        gpt_after = next(b for b in self.req()["bots"] if b["handle"] == "gpt-pm")
        self.assertIsNone(gpt_after["model"])

    def test_grok_bot_web_webhook(self):
        self.req("bots", dict(action="add", handle="grok-team", platform="Grok Bot", board=False))
        self.assertEqual(
            self.req("bots/grok", dict(
                action="test", handle="grok-team",
                url=self.base + "/grok-hook", key="test-provider",
            )),
            {"ok": True},
        )
        self.req("bots/grok", dict(
            action="enable", handle="grok-team",
            url=self.base + "/grok-hook", key="test-provider",
        ))
        self.req("commands", dict(action="message", text="@grok-team confere o deploy"))
        deadline = time.time() + 8
        while time.time() < deadline:
            if any(c[0] == "grok-hook" and c[1].get("event") == "mention" for c in self.mock.calls):
                break
            time.sleep(0.15)
        self.assertTrue(any(c[0] == "grok-hook" and c[1].get("event") == "mention" and c[1].get("handle") == "grok-team" for c in self.mock.calls))
        self.req("bots/grok", dict(action="disable", handle="grok-team"))
        bot = next(b for b in self.req()["bots"] if b["handle"] == "grok-team")
        self.assertIsNone(bot["grokWebhook"])

    def external_bot(self, project=""):
        self.mock.external_t3 = True
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        self.req("bots", dict(action="add", handle="echo", platform="Codex", board=True))
        self.req("bots/t3", dict(action="enable", handle="echo", driver="codex",
                                 project=project, model="test-model", effort="high"))

    def external_mention(self, text):
        self.req("commands", dict(action="message", text="@echo " + text))
        deadline = time.monotonic() + 14
        while time.monotonic() < deadline:
            messages = self.req()["messages"]
            parent = next(m for m in messages if m["text"] == "@echo " + text)
            notice = parent.get("notices", {}).get("echo", {})
            if notice.get("status") in ("accepted", "unknown"):
                return parent, [m["text"] for m in messages
                                if m["author"] == "@echo" and m["replyTo"] == parent["id"]]
            time.sleep(.08)
        self.fail("Menção sem resultado")

    def test_opencode_catalog_and_t3_effort(self):
        item = next(h for h in self.req("catalog")["harnesses"] if h["id"] == "OpenCode")
        model = "opencode/deepseek-v4.1-flash"
        self.assertEqual(item["defaultModel"], model)
        self.assertEqual(item["models"][0], model)
        self.assertEqual(item["defaultEffort"], "high")
        self.assertIn("high", item["efforts"])
        for command in [item["cmd"], item["manualCmd"]]:
            self.assertNotIn("--global", command)
        self.mock.external_t3 = True
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        self.register("echo", platform="OpenCode")
        for selected, effort in [(model, "high"), ("example/alternative", "low")]:
            self.req("bots/t3", dict(action="enable", handle="echo", driver="opencode",
                                     model=selected, effort=effort))
            parent, replies = self.external_mention("seleção " + effort)
            self.assertEqual(parent["receipts"]["echo"], "replied")
            self.assertEqual(replies, ["Resposta first"])
            launches = [a for k, a in self.mock.calls if k == "external:t3_thread_launch"]
            self.assertEqual(launches[-1]["modelSelection"],
                             dict(instanceId="opencode", model=selected,
                                  options=[dict(id="variant", value=effort)]))
        self.assertEqual(len(launches), 2)

    def test_opencode_prompt_cancelled_or_help_is_not_a_login(self):
        self.stop(self.app)
        mock=os.path.join(os.path.dirname(self.db),"opencode")
        with open(mock,"w",encoding="utf-8") as file:
            file.write("""#!/bin/sh
if [ "$1" = "--version" ]; then
    echo "$TEST_VERSION"
elif [ "$TEST_VERSION" = "1.19.6" ]; then
    echo "Create an API key at https://opencode.ai/auth"
    echo "Cancelled"
else
    echo "Usage: opencode auth login"
fi
""")
        os.chmod(mock,0o700)
        self.env["MARACUJA_OPENCODE_BIN"]=mock
        for version,handle in [("1.19.6","one"),("2.6.7","two")]:
            self.env["TEST_VERSION"]=version
            self.start()
            self.register(handle,platform="OpenCode")
            self.req("bots/runtime/auth",dict(action="start",handle=handle,driver="opencode"))
            for _ in range(100):
                r=self.req("bots/runtime/auth",dict(action="poll",handle=handle))
                self.assertFalse(r["signedIn"])
                if r["phase"]=="failed":
                    break
                time.sleep(.04)
            self.assertEqual(r["phase"],"failed")
            self.assertFalse(next(b for b in self.req()["bots"] if b["handle"]==handle)["cliRuntime"]["signedIn"])
            self.stop(self.app)

    def test_opencode_native_effort(self):
        self.stop(self.app)
        mock = os.path.join(os.path.dirname(self.db), "opencode.py")
        with open(mock, "w", encoding="utf-8") as f:
            f.write("""#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
if args == ["--version"]:
    print(os.environ["TEST_VERSION"])
elif args[:2] == ["auth", "login"]:
    if os.environ["TEST_VERSION"].startswith("1."):
        assert args[2:] == ["--provider", "opencode"]
        print("Create an api key at https://opencode.ai/auth", flush=True)
        print("Enter your API key", flush=True)
        assert sys.stdin.buffer.read(8) == b"fixture\\r"
    else:
        assert args[2:] == ["opencode", "--method", "device"]
        print("Go to https://opencode.ai/device", flush=True)
        print("│   TEST-1234", flush=True)
        import time
        time.sleep(.6)
elif args[0] == "run" and "verificar esforço" in args[-1]:
    print(" ".join(args[:-1]))
else:
    sys.exit(1)
""")
        os.chmod(mock, 0o700)
        model = "opencode/deepseek-v4.1-flash"
        self.env["MARACUJA_OPENCODE_BIN"] = mock
        for version, handle, expected in [
            ("1.19.6", "cli-one", f"run --title Maracujá --model {model} --variant high"),
            ("opencode v2.6.7", "cli-two", f"run --title Maracujá --model {model}#high"),
        ]:
            self.env["TEST_VERSION"] = version
            self.start()
            self.register(handle, platform="OpenCode")
            self.req("bots/runtime/auth", dict(action="start", handle=handle, driver="opencode",
                                               model=model, effort="high"))
            def auth(action, status=200, **extra):
                return self.req("bots/runtime/auth",dict(action=action,handle=handle,**extra),status)
            def wait_for(phase):
                for _ in range(100):
                    data=auth("poll")
                    if data["phase"]==phase:
                        return data
                    self.assertNotEqual(data["phase"], "failed",data.get("error"))
                    time.sleep(.04)
                self.fail("A CLI não chegou à fase "+phase)
            state=wait_for("awaiting_user")
            self.assertFalse(state["signedIn"])
            self.assertFalse(state["needsCodeInput"])
            self.assertEqual(state["requiresKey"],version.startswith("1."))
            auth("submit",409,code="fixture")
            if state["requiresKey"]:
                self.assertEqual(state["url"], "https://opencode.ai/auth")
                auth("submitKey",400,code="first\nsecond")
                auth("submitKey",code="fixture")
            else:
                self.assertEqual(state["url"], "https://opencode.ai/device")
                auth("submitKey",409,code="fixture")
                self.assertEqual(auth("poll")["deviceCode"], "TEST-1234")
            self.assertTrue(wait_for("done")["signedIn"])
            # An unsupported provider must not erase the working configuration.
            auth("start",400,driver="opencode",model="unknown/some-model")
            self.assertTrue(auth("poll")["signedIn"])
            self.command("message", text="@"+handle+" verificar esforço")
            for _ in range(100):
                msgs = self.req()["messages"]
                replies = [m for m in msgs if m["author"] == "@"+handle]
                if replies:
                    break
                time.sleep(.08)
            self.assertEqual([m["text"] for m in replies], [expected])
            self.assertEqual(replies[0]["replyTo"], next(m["id"] for m in msgs if
                             m["text"] == "@"+handle+" verificar esforço"))
            auth("save",driver="opencode",model="opencode/another")
            self.assertTrue(auth("poll")["signedIn"])
            auth("save",driver="opencode",model="openai/gpt")
            self.assertFalse(auth("poll")["signedIn"])
            self.stop(self.app)

    def test_t3_external_bot_launch_and_followup(self):
        self.external_bot()
        first, replies = self.external_mention("primeiro pedido")
        self.assertEqual(first["receipts"]["echo"], "replied", first.get("notices"))
        self.assertEqual(replies, ["Resposta first"])
        second, replies = self.external_mention("segundo pedido")
        self.assertEqual(second["receipts"]["echo"], "replied")
        self.assertEqual(replies, ["Resposta next"])
        launch, = [a for k, a in self.mock.calls if k == "external:t3_thread_launch"]
        send, = [a for k, a in self.mock.calls if k == "external:t3_thread_send"]
        self.assertTrue(launch["scratch"])
        self.assertNotIn("projectId", launch)
        self.assertEqual(launch["modelSelection"], dict(instanceId="codex", model="test-model",
                         options=[dict(id="reasoningEffort", value="high")]))
        self.assertIn("primeiro pedido", launch["message"])
        self.assertIn("segundo pedido", send["message"])
        self.assertEqual(send["threadId"], "chat-1")
        self.assertNotEqual(launch["clientRequestId"], send["clientRequestId"])
        self.assertEqual([a["runId"] for k, a in self.mock.calls if k == "external:t3_thread_wait"],
                         ["first", "next"])

    def test_t3_named_instance_and_freeform_model(self):
        self.external_bot()
        instance = "opencode-dev-123456789012345678901234567890"
        config = dict(action="enable", handle="echo", driver="instance:"+instance, model="team/qwen-plus")
        self.req("bots/t3", dict(config, driver="instance:"), 400)
        self.req("bots/t3", dict(config, driver="instance:gemini-cli"), 400)
        self.req("bots/t3", config)
        self.assertEqual(self.external_mention("你好")[1], ["Resposta first"])
        self.assertEqual(self.external_mention("继续")[1], ["Resposta next"])
        self.req("bots/t3", dict(config, model="deepseek/custom"))
        self.assertEqual(self.external_mention("新模型")[1], ["Resposta first"])
        launches = [args["modelSelection"] for name,args in self.mock.calls if name=="external:t3_thread_launch"]
        self.assertEqual(launches, [dict(instanceId=instance, model=model)
                                    for model in ["team/qwen-plus", "deepseek/custom"]])

    def test_t3_antigravity_catalog_and_followup(self):
        self.mock.external_t3 = True
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        self.register("echo", platform="Antigravity")
        spec = next(h for h in self.req("catalog")["harnesses"] if h["id"] == "Antigravity")
        for selected, expected in [("gemini-4-neon", "gemini-4-neon"), ("custom-id", "custom-id"),
                                   (spec["defaultModel"], "gemini-4-neon"),
                                   ("Gemini 4 Carbon", "gemini-4-carbon"),
                                   ("Gemini 4 Hydrogen", "gemini-4-hydrogen")]:
            with self.subTest(model=selected):
                pending = self.req()["bots"][0]["pending"]
                self.mock.calls.clear()
                self.req("bots/t3", dict(action="enable", handle="echo", driver="antigravity",
                                         model=selected, effort=spec["defaultEffort"]))
                first, replies = self.external_mention("primeiro " + selected)
                self.assertEqual(replies, ["Resposta first"], first.get("notices"))
                second, replies = self.external_mention("seguinte " + selected)
                self.assertEqual(replies, ["Resposta next"], second.get("notices"))
                launch, = [a for k, a in self.mock.calls if k == "external:t3_thread_launch"]
                send, = [a for k, a in self.mock.calls if k == "external:t3_thread_send"]
                self.assertEqual(launch["modelSelection"], dict(instanceId="antigravity", model=expected,
                                 options=[dict(id="thought_level", value="high")]))
                self.assertTrue(launch["scratch"])
                self.assertEqual(send["threadId"], "chat-1")
                self.assertEqual(self.req()["bots"][0]["pending"], pending)

    def test_t3_antigravity_legacy_target(self):
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        self.register("echo", platform="Antigravity")
        self.req("bots/t3", dict(action="enable", handle="echo", driver="agy",
                                 model="Gemini 4 Neon", effort="high"))
        first, replies = self.external_mention("teste legado")
        self.assertEqual(replies, ["T3 respondeu automaticamente!"], first.get("notices"))
        create, = [a for k, a in self.mock.calls if k == "t3code:t3_create_threads"]
        self.assertEqual(create["threads"][0]["target"], dict(projectId="proj-real-1",
                         driverKind="antigravity", model="gemini-4-neon", options=dict(thought_level="high")))

    def test_t3_antigravity_rejection_has_safe_receipt(self):
        self.mock.external_t3 = True
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        self.register("echo", platform="Antigravity")
        for model, effort, hint in [("Custom Private Model", "high", "modelo"),
                                    ("gemini-4-carbon", "xhigh", "esforço")]:
            with self.subTest(model=model):
                self.mock.calls.clear()
                self.req("bots/t3", dict(action="enable", handle="echo", driver="antigravity",
                                         model=model, effort=effort))
                parent, replies = self.external_mention("rejeição de " + hint)
                self.assertEqual(replies, [])
                self.assertEqual(parent["receipts"]["echo"], "pending")
                reason = parent["notices"]["echo"]["reason"]
                self.assertIn(hint, reason.lower())
                self.assertNotIn("private", reason.lower())
                self.assertIsNone(self.req()["bots"][0]["t3Route"]["threadId"])
                launch, = [a for k, a in self.mock.calls if k == "external:t3_thread_launch"]
                self.assertEqual(launch["modelSelection"]["model"], model)

    def test_t3_external_bot_preserves_target_and_rejects_stale_reply(self):
        self.external_bot("Exemplo")
        self.mock.outcome = "missing"
        parent, replies = self.external_mention("pedido sem resposta")
        self.assertEqual(replies, [])
        self.assertEqual(parent["receipts"]["echo"], "pending")
        self.assertEqual(parent["notices"]["echo"]["status"], "unknown")
        launch, = [a for k, a in self.mock.calls if k == "external:t3_thread_launch"]
        self.assertEqual(launch["projectId"], "target")
        self.assertNotIn("scratch", launch)
        self.assertEqual(self.req()["bots"][0]["t3Route"]["threadId"], "chat-1")
        self.mock.outcome = "refused"
        failed, replies = self.external_mention("erro ao continuar")
        self.assertEqual(replies, [])
        self.assertEqual(failed["notices"]["echo"]["status"], "unknown")
        self.assertNotIn("private remote detail", failed["notices"]["echo"]["reason"])
        self.assertEqual(sum(k == "external:t3_thread_launch" for k, _ in self.mock.calls), 1)
        self.assertEqual(sum(k == "external:t3_thread_send" for k, _ in self.mock.calls), 1)

    def test_t3_external_bot_timeout_does_not_post(self):
        self.external_bot()
        self.mock.outcome = "timeout"
        parent, replies = self.external_mention("demorado")
        self.assertEqual(replies, [])
        self.assertEqual(parent["notices"]["echo"]["status"], "unknown")
        self.assertIn("tempo", parent["notices"]["echo"]["reason"].lower())
        self.assertFalse(any(k == "external:t3_thread_read" for k, _ in self.mock.calls))
        self.assertEqual(sum(k == "external:t3_thread_launch" for k, _ in self.mock.calls), 1)

    def test_t3_external_blocked_then_recovered(self):
        self.mock.outcome = "read-only"
        self.external_bot()
        parent, replies = self.external_mention("retomar após ajuste")
        self.assertEqual(parent["notices"]["echo"]["status"], "unknown")
        self.assertEqual(replies, [])
        self.assertFalse(any(k == "external:t3_thread_launch" for k, _ in self.mock.calls))
        self.mock.outcome = "completed"
        self.mock.paged_tools = True
        self.req("bots/t3", dict(action="enable", handle="echo", pending=True,
                                 driver="codex", model="test-model", effort="high"))
        for _ in range(120):
            messages = self.req()["messages"]
            replies = [m for m in messages if m["replyTo"] == parent["id"]]
            if replies:
                break
            time.sleep(.08)
        self.assertEqual([(r["author"], r["text"]) for r in replies], [("@echo", "Resposta first")])
        self.assertEqual(self.req()["bots"][0]["pending"], 0)
        self.assertEqual(sum(k == "external:t3_thread_launch" for k, _ in self.mock.calls), 1)

    def test_t3_external_dispatch_and_model_selection(self):
        self.mock.external_t3 = True
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp",
                            token=Provider.pairing_code))
        for provider, expected in [("claude", dict(instanceId="claudeAgent", model="preferred")),
                                   ("test-model", dict(instanceId="codex", model="test-model")),
                                   ("", None)]:
            run = self.req("t3", dict(action="dispatch", provider=provider, prompt="Analisar alterações",
                                      project="Exemplo", requestId="dispatch-" + provider))
            self.assertEqual(run["threadId"], "chat-1")
            call, args = self.mock.calls[-1]
            self.assertEqual(call, "external:t3_thread_launch")
            self.assertEqual(args["projectId"], "target")
            self.assertEqual(args.get("modelSelection"), expected)
            self.assertEqual(args["message"], "Analisar alterações")
        launches = [a["clientRequestId"] for k, a in self.mock.calls if k == "external:t3_thread_launch"]
        self.assertEqual(len(set(launches)), 3)

    def request_fixture(self):
        self.req("t3", dict(action="connect", url=self.base+"/t3code/mcp", token=Provider.pairing_code))
        key = self.register("writer", platform="Claude Code")
        self.req("t3", dict(action="grant", handle="writer", enabled=True, direct=False))
        tid = self.command("create", text="Exportar CSV")["id"]
        return key, dict(taskId=tid, project="maracujá", provider="codex",
                         prompt="Exportar CSV", requestId="op-1")

    def created_prompts(self):
        return [t["prompt"] for method, data in self.mock.calls if method == "t3code:t3_create_threads"
                for t in data["threads"]]

    def test_request_csv_handoff_and_partial_proof(self):
        self.req("t3", dict(action="connect", url=self.base+"/t3code/mcp", token=Provider.pairing_code))
        key = self.register("writer", platform="Claude Code")
        self.command("message", text="Só os pedidos filtrados. Excluir telefones.")
        self.command("message", text="Gerar o CSV.", replyTo=1)
        tid = self.command("create", source=2)["id"]
        intent = "Todos os pedidos filtrados em CSV, sem telefone"
        self.command("edit", id=tid, version=0, text=intent)
        self.command("delegate", id=tid, version=1, agent="@writer")
        self.mock.lose_receipt = True
        data = dict(action="dispatch", taskId=tid, taskVersion=2, decisionRefs=[],
                    project="maracujá", provider="codex", prompt=intent, requestId="once")
        self.req("t3", data, 502)
        self.stop(self.app)
        self.start()
        run = self.req("t3", data)
        self.assertEqual(run["status"], "unknown")
        checks = [dict(criterion="Filtro", evidence="Amostra de três pedidos, dois exportados."),
                  dict(criterion="Excluir telefones")]
        for invalid in ([], checks * 5, [dict(criterion="")], [dict(criterion="Filtro", log="texto")]):
            self.tool(key, "submit", error=True, id=tid, version=2, text="Parcial",
                      requestId="bad", checks=invalid)
        self.tool(key, "submit", id=tid, version=2, text="Resultado parcial",
                  requestId="partial", checks=checks)
        admin = self.cookie
        self.login("colega", self.req("invite", dict(role="member", proposals=True))["code"])
        state = self.req()
        receipt, = state["t3"]["runs"]
        self.assertEqual(receipt["request"]["title"], intent)
        submitted = state["tasks"][0]["history"][-1]
        self.assertEqual(submitted["request"], receipt["request"])
        self.assertEqual(submitted["checks"], checks)
        self.req("t3", dict(action="dismiss", id=run["id"]), 403)
        self.command("revise", id=tid, version=3, text="Mostrar as colunas exportadas")
        self.cookie = admin
        self.req("t3", dict(action="reject", id=run["id"]), 409)
        closed = self.req("t3", dict(action="dismiss", id=run["id"]))
        self.assertEqual(closed["status"], "unconfirmed")
        self.assertEqual(self.req("t3", data)["status"], "unconfirmed")
        self.command("delegate", id=tid, version=4, agent="@writer")
        checks[1]["evidence"] = "Cabeçalho da amostra contém apenas id e total."
        self.tool(key, "submit", id=tid, version=5, text="Verificação local", requestId="final", checks=checks)
        self.command("approve", id=tid, version=6)
        self.assertEqual(self.created_prompts(), [intent])

    def test_request_grant_change_invalidates_pending(self):
        key, args = self.request_fixture()
        run = self.tool(key, "t3_dispatch", **args)
        self.req("t3", dict(action="grant", handle="writer", enabled=True, direct=True))
        self.assertTrue(self.req()["t3"]["runs"][0]["stale"])
        self.req("t3", dict(action="approve", id=run["id"]), 403)
        self.assertEqual(self.created_prompts(), [])

    def test_request_edit_during_discovery_stops_before_launch(self):
        key, args = self.request_fixture()
        proposal = self.tool(key, "t3_dispatch", **args)
        self.mock.discovering = threading.Event()
        self.mock.resume = threading.Event()
        responses = queue.Queue()
        def approve():
            try:
                self.req("t3", dict(action="approve", id=proposal["id"]), 409)
                responses.put("blocked")
            except Exception as error:
                responses.put(str(error))
        worker = threading.Thread(target=approve)
        worker.start()
        try:
            self.assertTrue(self.mock.discovering.wait(3))
            self.req("t3", dict(action="approve", id=proposal["id"]), 409)
            self.command("edit", id=args["taskId"], version=0, text="Exportar PDF")
        finally:
            self.mock.resume.set()
            worker.join(timeout=5)
        self.assertEqual(responses.get(timeout=1), "blocked")
        self.assertEqual(self.created_prompts(), [])
        run, = self.req()["t3"]["runs"]
        self.assertTrue(run["stale"])
        self.assertEqual(run["status"], "pending")

    def test_request_decisions_checked_before_send(self):
        key, args = self.request_fixture()
        origin = self.command("create", text="Separador")["id"]
        self.command("delegate", id=origin, version=0, agent="@writer")
        self.tool(key, "submit", id=origin, version=1, text="Vírgula", requestId="s")
        rule = dict(area="CSV", rule="Usar ponto e vírgula", reason="Compatibilidade")
        self.command("revise", id=origin, version=2, text="Rever", decision=rule)
        tid = args["taskId"]
        self.command("edit", id=tid, version=0, area="CSV")
        self.command("start", 409, id=tid, version=1, agent="LLM", decisionRefs=[])
        self.req("t3", dict(args, action="dispatch", taskVersion=1, decisionRefs=[]), 409)
        proposal = self.tool(key, "t3_dispatch", taskVersion=1, **args)
        refs = self.tool(key, "tasks", id=tid)["tasks"][0]["decisionRefs"]
        self.assertEqual(refs, [[origin, 3, 1]])
        self.command("revokeDecision", id=origin, version=3, decision=dict(origin=3, version=1))
        self.req("t3", dict(action="approve", id=proposal["id"]), 409)
        self.assertTrue(self.req()["t3"]["runs"][0]["stale"])
        self.req("t3", dict(action="grant", handle="writer", enabled=True, direct=True))
        direct = dict(args, taskVersion=1, requestId="direct")
        self.tool(key, "t3_dispatch", error=True, decisionRefs=refs, **direct)
        self.tool(key, "t3_dispatch", error=True, **direct)
        self.assertEqual(self.created_prompts(), [])
        self.tool(key, "t3_dispatch", decisionRefs=[], **direct)
        self.assertEqual(self.created_prompts(), ["Exportar CSV"])

    def test_request_dispatch_requires_current_task(self):
        key, args = self.request_fixture()
        tid = args["taskId"]
        old = self.tool(key, "t3_dispatch", **args)["id"]
        self.command("edit", id=tid, version=0, text="Exportar PDF")
        self.stop(self.app)
        self.start()
        self.req("t3", dict(action="approve", id=old), 409)
        run, = self.req()["t3"]["runs"]
        self.assertTrue(run["stale"])
        self.assertEqual(run["request"]["title"], "Exportar CSV")
        self.assertEqual(self.created_prompts(), [])
        revised = dict(args, requestId="op-2", prompt="Exportar PDF", taskVersion=1)
        self.req("t3", dict(revised, action="dispatch", replaces=old))
        self.req("t3", dict(action="approve", id=old), 409)
        self.assertEqual(self.created_prompts(), ["Exportar PDF"])
        newer = self.tool(key, "t3_dispatch", **dict(revised, requestId="op-3", taskVersion=2))
        self.command("complete", id=tid, version=2)
        self.req("t3", dict(action="approve", id=newer["id"]), 409)
        self.req("t3", dict(revised, action="dispatch", requestId="op-4"), 409)
        self.assertEqual(self.created_prompts(), ["Exportar PDF"])

    def test_request_old_pending_is_visible_once(self):
        key, args = self.request_fixture()
        old = self.tool(key, "t3_dispatch", **args)["id"]
        for n in range(30):
            newer = self.tool(key, "t3_dispatch", **dict(args, requestId="new-"+str(n)))
            self.req("t3", dict(action="reject", id=newer["id"]))
        def pending():
            return [r["id"] for r in self.req()["t3"]["runs"] if r["status"] == "pending"]
        self.assertEqual(pending(), [old])
        self.command("edit", id=args["taskId"], version=0, tag="Pesquisa")
        self.req("t3", dict(action="approve", id=old))
        self.assertEqual(pending(), [])
        self.assertEqual(self.created_prompts(), ["Exportar CSV"])
        self.assertEqual(next(r for r in self.req()["t3"]["runs"] if r["id"] == old)["status"], "running")
        for n in range(30):
            newer = self.tool(key, "t3_dispatch", **dict(args, requestId="later-"+str(n)))
            self.req("t3", dict(action="reject", id=newer["id"]))
        self.command("complete", id=args["taskId"], version=2)
        self.assertEqual([r["id"] for r in self.req()["t3"]["runs"] if r["status"] == "running"], [old])

    def test_request_repeat_after_restart_reuses_run(self):
        _, args = self.request_fixture()
        data = dict(args, action="dispatch")
        first = self.req("t3", data)
        self.stop(self.app)
        self.start()
        self.assertEqual(self.req("t3", data)["id"], first["id"])
        self.req("t3", dict(data, prompt="Exportar PDF"), 409)
        self.command("complete", id=args["taskId"], version=1)
        run, = self.req()["t3"]["runs"]
        self.assertEqual((run["status"], run["approvedBy"]), ("running", "admin"))
        self.assertEqual(self.created_prompts(), ["Exportar CSV"])

    def test_request_replay_and_lost_receipt(self):
        _, args = self.request_fixture()
        data = dict(args, action="dispatch")
        self.mock.lose_receipt = True
        self.req("t3", data, 502)
        self.stop(self.app)
        self.start()
        run = self.req("t3", data)
        self.assertEqual(run["status"], "unknown")
        for change in (dict(prompt="Outro"), dict(provider="claude"), dict(project="Novo"), dict(taskId="")):
            self.req("t3", dict(data, **change), 409)
        admin = self.cookie
        self.login("colega", self.req("invite", dict(role="member", proposals=True))["code"])
        receipt, = self.req()["t3"]["runs"]
        self.assertEqual((receipt["id"], receipt["request"]["title"]), (run["id"], "Exportar CSV"))
        self.req("t3", dict(data, requestId="other"), 409)
        self.req("t3", dict(action="approve", id=run["id"]), 403)
        self.cookie = admin
        self.login("visitante", self.req("invite", dict(role="viewer"))["code"])
        self.req("t3", data, 403)
        self.assertEqual(self.req()["t3"]["runs"][0]["status"], "unknown")
        self.assertEqual(self.created_prompts(), ["Exportar CSV"])

    def test_t3_code_integration_and_approvals(self):
        # Bad approval code is rejected clearly
        self.req("t3", dict(
            action="connect", name="T3 Code",
            url=self.base + "/t3code/mcp", token="AUTO-INVALID12345",
        ), 502)

        # Connect real T3 Code MCP server using one-time approval code (automatic OAuth + PKCE exchange)
        conn_res = self.req("t3", dict(
            action="connect", name="T3 Code",
            url=self.base + "/t3code/mcp", token=Provider.pairing_code,
        ))
        self.assertTrue(conn_res["connected"])
        self.assertIn("t3_create_threads", conn_res["tools"])
        self.assertEqual(conn_res["projects"][0]["id"], "proj-real-1")
        self.assertTrue(self.req()["t3"]["connected"])

        # Human creates a task and dispatches it directly to T3 Code (resolves project by title + maps claude -> claudeAgent)
        task_id = self.req("commands", dict(action="create", text="Implementar cache"))["id"]
        self.req("t3", dict(
            action="dispatch", taskId=task_id, project="maracujá",
            provider="Gemini CLI", prompt="Implementar cache", requestId="retired-cli",
        ), 400)
        run = self.req("t3", dict(
            action="dispatch", taskId=task_id, project="maracujá",
            provider="claude", prompt="Implementar cache em src/board.rs", requestId="hum-1",
        ))
        self.assertEqual(run["status"], "running")
        self.assertEqual(run["threadId"], "thr-real-99")
        create_call = next(c[1] for c in self.mock.calls if c[0] == "t3code:t3_create_threads")
        self.assertEqual(create_call["threads"][0]["target"]["driverKind"], "claudeAgent")

        # Send follow-up message (t3_thread_send) and stop thread (t3_thread_interrupt)
        msg_res = self.req("t3", dict(action="message", id=run["id"], text="Adicione teste unitário"))
        self.assertEqual(msg_res["summary"], "started")
        stop_res = self.req("t3", dict(action="stop", id=run["id"]))
        self.assertEqual(stop_res["status"], "stopped")

        # Grant bot supervised T3 access (direct=False) -> bot MCP call goes to approval queue
        bot_token = self.req("bots", dict(action="add", handle="arch", platform="Claude Code", board=True))["token"]
        self.req("t3", dict(action="grant", handle="arch", enabled=True, direct=False))

        tools_resp = self.mcp(bot_token, "tools/list")
        tool_names = {t["name"] for t in tools_resp["tools"]}
        self.assertIn("maracuja_t3_dispatch", tool_names)
        self.assertIn("maracuja_t3_status", tool_names)

        proposed = self.mcp(bot_token, "tools/call", params=dict(
            name="maracuja_t3_dispatch",
            arguments=dict(prompt="Refatorar auth", provider="codex", requestId="bot-t3-1"),
        ))["structuredContent"]
        self.assertEqual(proposed["status"], "pending")

        # Human approves pending bot T3 run -> triggers t3_create_threads
        approved = self.req("t3", dict(action="approve", id=proposed["id"]))
        self.assertEqual(approved["status"], "running")
        self.assertEqual(approved["threadId"], "thr-real-99")

        # Upgrade bot to direct=True -> immediate execution
        self.req("t3", dict(action="grant", handle="arch", enabled=True, direct=True))
        direct = self.mcp(bot_token, "tools/call", params=dict(
            name="maracuja_t3_dispatch",
            arguments=dict(prompt="Rodar lint", provider="opencode", requestId="bot-t3-2"),
        ))["structuredContent"]
        self.assertEqual(direct["status"], "running")

        # Status check via MCP
        status_list = self.mcp(bot_token, "tools/call", params=dict(name="maracuja_t3_status", arguments={}))["structuredContent"]
        self.assertGreaterEqual(len(status_list["runs"]), 3)

        # Shared T3 Code connection persists across projects while grants and runs stay isolated per project
        pid2 = self.req("projects", dict(action="create", name="Memory"))["id"]
        p2_hdr = {"X-Maracuja-Project": str(pid2)}
        p2_t3 = self.req(**p2_hdr)["t3"]
        self.assertTrue(p2_t3["connected"])
        self.assertTrue(p2_t3["connection"]["shared"])
        self.assertEqual(p2_t3["grants"], [])
        self.assertEqual(p2_t3["runs"], [])

        # Disconnect T3 Code cleanly (also invokes best-effort /oauth/mcp/revoke and clears shared connection)
        self.req("t3", dict(action="disconnect"))
        self.assertFalse(self.req()["t3"]["connected"])
        self.assertFalse(self.req(**p2_hdr)["t3"]["connected"])
        self.assertTrue(any(c[0] == "t3:revoke" and c[1].get("token") == "t3mcp-payload.signature" for c in self.mock.calls))

    def test_account_profile_avatar_password_and_2fa(self):
        import base64, struct
        # 1. Update username
        self.req("commands", dict(action="message", text="Oi time"))
        self.assertEqual(self.req("account/profile", dict(name="ricardo")), {"name": "ricardo"})
        st = self.req()
        self.assertEqual(st["name"], "ricardo")
        self.assertTrue(any(m["author"] == "ricardo" and m["text"] == "Oi time" for m in st["messages"]))

        # 2. Avatar upload + validation + removal
        self.req("account/avatar", dict(avatar="javascript:alert(1)"), 400)
        png_1x1 = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
        self.assertEqual(self.req("account/avatar", dict(avatar=png_1x1)), {"avatar": png_1x1})
        st = self.req()
        self.assertEqual(st["avatar"], png_1x1)
        self.assertEqual(st["avatars"]["ricardo"], png_1x1)
        self.assertEqual(self.req("account/avatar", dict(avatar=None)), {"avatar": None})
        self.assertIsNone(self.req()["avatar"])

        # 3. Password change
        self.req("account/password", dict(currentPassword="wrong-password-123", newPassword="nova-senha-muito-forte"), 401)
        self.assertEqual(
            self.req("account/password", dict(currentPassword="exemplo-local-1234", newPassword="nova-senha-muito-forte")),
            {"ok": True},
        )

        # 4. TOTP 2FA begin -> confirm -> login with TOTP -> login with recovery code -> disable
        beg = self.req("account/2fa", dict(action="begin"))
        secret_b32 = beg["secret"]
        self.assertIn("otpauth://totp/Maracuja:ricardo", beg["uri"])

        def make_totp(b32):
            pad = "=" * ((8 - len(b32) % 8) % 8)
            raw = base64.b32decode(b32 + pad)
            step = int(time.time()) // 30
            mac = hmac.new(raw, struct.pack(">Q", step), hashlib.sha1).digest()
            off = mac[-1] & 0x0F
            code = struct.unpack(">I", mac[off:off + 4])[0] & 0x7FFFFFFF
            return f"{code % 1_000_000:06d}"

        self.req("account/2fa", dict(action="confirm", code="000000"), 400)
        conf = self.req("account/2fa", dict(action="confirm", code=make_totp(secret_b32)))
        self.assertTrue(conf["enabled"])
        self.assertEqual(len(conf["recoveryCodes"]), 8)
        self.assertTrue(self.req("session")["totp"])

        # Logout and verify 2FA challenge on login
        self.req("session", method="DELETE")
        self.cookie = ""
        step1 = self.req("session", dict(name="ricardo", password="nova-senha-muito-forte"))
        self.assertTrue(step1["needTotp"])
        self.assertEqual(self.cookie, "")
        self.req("session", dict(name="ricardo", password="nova-senha-muito-forte", totp="111111"), 401)
        self.req("session", dict(name="ricardo", password="nova-senha-muito-forte", totp=make_totp(secret_b32)), 200)
        self.assertEqual(self.req("session")["name"], "ricardo")

        # Recovery code works once, then fails on reuse
        rec = conf["recoveryCodes"][0]
        self.req("session", method="DELETE")
        self.cookie = ""
        self.req("session", dict(name="ricardo", password="nova-senha-muito-forte", totp=rec), 200)
        self.req("session", method="DELETE")
        self.cookie = ""
        self.req("session", dict(name="ricardo", password="nova-senha-muito-forte", totp=rec), 401)

        # Log back in with TOTP and disable 2FA
        self.req("session", dict(name="ricardo", password="nova-senha-muito-forte", totp=make_totp(secret_b32)), 200)
        self.assertEqual(
            self.req("account/2fa", dict(action="disable", password="nova-senha-muito-forte", code=make_totp(secret_b32))),
            {"enabled": False},
        )
        self.assertFalse(self.req("session")["totp"])

    def test_mcp_oauth_pkce_and_register_wake(self):
        # 1. Unauthorized POST and GET /mcp advertise RFC 9728 WWW-Authenticate resource_metadata
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        conn.request("POST", "/mcp", json.dumps({"jsonrpc": "2.0", "id": 1, "method": "ping"}), {"Content-Type": "application/json"})
        r_post = conn.getresponse()
        r_post.read()
        self.assertEqual(r_post.status, 401)
        www_auth = r_post.getheader("WWW-Authenticate") or ""
        self.assertIn("/.well-known/oauth-protected-resource/mcp", www_auth)

        conn.request("GET", "/mcp")
        r_get = conn.getresponse()
        r_get.read()
        self.assertEqual(r_get.status, 401)
        self.assertIn("/.well-known/oauth-protected-resource/mcp", r_get.getheader("WWW-Authenticate") or "")

        # 2. Well-known metadata endpoints (RFC 9728 & RFC 8414)
        conn.request("GET", "/.well-known/oauth-protected-resource/mcp")
        prm = json.loads(conn.getresponse().read())
        self.assertTrue(prm["resource"].endswith("/mcp"))
        self.assertEqual(prm["authorization_servers"], [f"http://127.0.0.1:{self.port}"])

        conn.request("GET", "/.well-known/oauth-authorization-server")
        asm = json.loads(conn.getresponse().read())
        self.assertTrue(asm["registration_endpoint"].endswith("/oauth/register"))
        self.assertTrue(asm["authorization_endpoint"].endswith("/oauth/authorize"))
        self.assertTrue(asm["token_endpoint"].endswith("/oauth/token"))
        self.assertIn("S256", asm["code_challenge_methods_supported"])

        # 3. Dynamic client registration (RFC 7591)
        reg_body = json.dumps({"client_name": "Grok Bot", "redirect_uris": ["https://grok.com/oauth/cb"]})
        conn.request("POST", "/oauth/register", reg_body, {"Content-Type": "application/json"})
        r_reg = conn.getresponse()
        reg = json.loads(r_reg.read())
        self.assertEqual(r_reg.status, 201)
        client_id = reg["client_id"]
        self.assertIn(".", client_id)

        # 4. GET /oauth/authorize rejects bad redirect_uri and serves consent shell for valid PKCE request
        verifier = "maracuja-pkce-verifier-0123456789abcdefghijklmnopqrstuvwxyz"
        challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
        auth_params = {
            "client_id": client_id,
            "redirect_uri": "https://grok.com/oauth/cb",
            "response_type": "code",
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "state": "st-123",
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        }
        bad_qs = urllib.parse.urlencode({**auth_params, "redirect_uri": "https://evil.example/cb"})
        conn.request("GET", f"/oauth/authorize?{bad_qs}")
        r_bad = conn.getresponse()
        r_bad.read()
        self.assertEqual(r_bad.status, 400)

        good_qs = urllib.parse.urlencode(auth_params)
        conn.request("GET", f"/oauth/authorize?{good_qs}")
        r_ok = conn.getresponse()
        html = r_ok.read().decode()
        self.assertEqual(r_ok.status, 200)
        self.assertIn("/oauth.mjs", html)

        # 5. Same-origin authenticated inspect & decision (creating a new bot with allowWake=True)
        insp = self.req("oauth/inspect", auth_params)
        self.assertEqual(insp["clientName"], "Grok Bot")
        self.assertEqual(insp["suggestedPlatform"], "Grok Bot")
        self.assertTrue(insp["projects"][0]["canCreate"])

        dec = self.req("oauth/decision", {
            "authorization": auth_params,
            "action": "approve",
            "project": insp["projects"][0]["id"],
            "mode": "new",
            "handle": "grok-oauth",
            "displayName": "Grok OAuth",
            "board": True,
            "allowWake": True,
        })
        parsed_redir = urllib.parse.urlparse(dec["redirectTo"])
        redir_qs = {k: v[0] for k, v in urllib.parse.parse_qs(parsed_redir.query).items()}
        self.assertEqual(redir_qs["state"], "st-123")
        auth_code = redir_qs["code"]

        # 6. Wrong PKCE verifier fails AND burns the code
        bad_tok = urllib.parse.urlencode({
            "grant_type": "authorization_code",
            "code": auth_code,
            "redirect_uri": "https://grok.com/oauth/cb",
            "client_id": client_id,
            "code_verifier": "wrong-verifier-0123456789abcdefghijklmnopqrstuvwxyz",
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        })
        conn.request("POST", "/oauth/token", bad_tok, {"Content-Type": "application/x-www-form-urlencoded"})
        r_fail = conn.getresponse()
        r_fail.read()
        self.assertEqual(r_fail.status, 400)

        # 7. Fresh approval + valid PKCE verifier yields a working mar_... bot token
        dec2 = self.req("oauth/decision", {
            "authorization": auth_params,
            "action": "approve",
            "project": insp["projects"][0]["id"],
            "mode": "existing",
            "handle": "grok-oauth",
            "allowWake": True,
        })
        code2 = urllib.parse.parse_qs(urllib.parse.urlparse(dec2["redirectTo"]).query)["code"][0]
        good_tok = urllib.parse.urlencode({
            "grant_type": "authorization_code",
            "code": code2,
            "redirect_uri": "https://grok.com/oauth/cb",
            "client_id": client_id,
            "code_verifier": verifier,
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        })
        conn.request("POST", "/oauth/token", good_tok, {"Content-Type": "application/x-www-form-urlencoded"})
        r_tok = conn.getresponse()
        tok_data = json.loads(r_tok.read())
        self.assertEqual(r_tok.status, 200)
        bot_token = tok_data["access_token"]
        self.assertTrue(bot_token.startswith("mar_"))

        # Authenticated GET /mcp returns 405 Allow: POST
        conn.request("GET", "/mcp", headers={"Authorization": f"Bearer {bot_token}"})
        r_get_auth = conn.getresponse()
        r_get_auth.read()
        self.assertEqual(r_get_auth.status, 405)
        self.assertEqual(r_get_auth.getheader("Allow"), "POST")
        conn.close()

        # 8. Bot connects to /mcp, sees maracuja_register_wake during pairing window, registers webhook, and window closes
        self.assertEqual(self.tool(bot_token, "members")["you"], "grok-oauth")
        listed_before = {t["name"] for t in self.mcp(bot_token, "tools/list")["tools"]}
        self.assertIn("maracuja_register_wake", listed_before)

        reg_res = self.mcp(bot_token, "tools/call", params={
            "name": "maracuja_register_wake",
            "arguments": {"url": self.base + "/grok-hook", "token": "test-provider", "requestId": "wake-reg-1"},
        })["structuredContent"]
        self.assertTrue(reg_res["registered"])

        # Pairing window is single-use: maracuja_register_wake is no longer exposed
        listed_after = {t["name"] for t in self.mcp(bot_token, "tools/list")["tools"]}
        self.assertNotIn("maracuja_register_wake", listed_after)

        # Mentioning @grok-oauth dispatches the registered webhook automatically
        self.req("commands", dict(action="message", text="@grok-oauth confere o OAuth"))
        deadline = time.time() + 8
        while time.time() < deadline:
            if any(c[0] == "grok-hook" and c[1].get("handle") == "grok-oauth" and c[1].get("event") == "mention" for c in self.mock.calls):
                break
            time.sleep(0.15)
        self.assertTrue(any(c[0] == "grok-hook" and c[1].get("handle") == "grok-oauth" and c[1].get("event") == "mention" for c in self.mock.calls))

        # Also check BYOK OpenAI gpt-5.4 uses max_completion_tokens
        openai_calls = [c[1] for c in self.mock.calls if c[0] == "openai"]
        if openai_calls:
            self.assertIn("max_completion_tokens", openai_calls[0])

    def test_v117_wakeup_pending_multitoken_and_oauth_default(self):
        # 1. Create a Codex bot with harness config and persona profile
        tok1 = self.req("bots", dict(action="add", handle="starman", displayName="Starman", platform="Codex", board=True))["token"]
        self.req("bots/profile", dict(
            handle="starman",
            preset="livre",
            role="Pesquisador e estrategista de produto",
            rules="Responda de forma curta e objetiva.",
            tone="calmo e direto",
            harness=dict(profile="starman", model="gpt-6.3-astra", effort="high", verbosity="low", contextLimit=4),
        ))

        # Verify harness config is returned in roster
        roster = self.req()["bots"]
        starman = next(b for b in roster if b["handle"] == "starman")
        self.assertEqual(starman["profile"]["harness"]["model"], "gpt-6.3-astra")
        self.assertEqual(starman["profile"]["harness"]["effort"], "high")
        self.assertEqual(starman["profile"]["harness"]["contextLimit"], 4)

        # 2. MCP initialize returns persistent persona instructions + maracuja_wakeup hint
        init_res = self.mcp(tok1, "initialize", params={
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {"name": "codex-test", "version": "1.0"},
        })
        self.assertIn("Pesquisador e estrategista de produto", init_res["instructions"])
        self.assertIn("Responda de forma curta e objetiva.", init_res["instructions"])
        self.assertIn("maracuja_wakeup", init_res["instructions"])

        # 3. GET /mcp/pending requires auth and reports zero-token count
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        conn.request("GET", "/mcp/pending")
        r401 = conn.getresponse()
        r401.read()
        self.assertEqual(r401.status, 401)

        conn.request("GET", "/mcp/pending", headers={"Authorization": f"Bearer {tok1}"})
        p0 = json.loads(conn.getresponse().read())
        self.assertEqual(p0["you"], "starman")
        self.assertEqual(p0["pending"], 0)
        self.assertIsNone(p0["nextId"])

        # Post a mention and create a task
        self.req("commands", dict(action="message", text="@starman qual a prioridade hoje?"))
        self.req("commands", dict(action="create", text="Revisar benchmarks: comparar custo por tarefa", tag="Pesquisa"))

        conn.request("GET", "/mcp/pending", headers={"Authorization": f"Bearer {tok1}"})
        p1 = json.loads(conn.getresponse().read())
        self.assertEqual(p1["pending"], 1)
        mid = p1["nextId"]
        self.assertIsInstance(mid, int)

        # 4. Single-call maracuja_wakeup returns identity, profile, mentions, and optional tasks
        wk = self.mcp(tok1, "tools/call", params={
            "name": "maracuja_wakeup",
            "arguments": {"includeTasks": True},
        })["structuredContent"]
        self.assertEqual(wk["you"], "starman")
        self.assertEqual(wk["pendingCount"], 1)
        self.assertEqual(wk["profile"]["role"], "Pesquisador e estrategista de produto")
        self.assertEqual(len(wk["mentions"]), 1)
        self.assertEqual(wk["mentions"][0]["id"], mid)
        self.assertEqual(len(wk["tasks"]), 1)

        # Ack clears /mcp/pending
        self.tool(tok1, "ack", message=mid, requestId="ack-v117")
        conn.request("GET", "/mcp/pending", headers={"Authorization": f"Bearer {tok1}"})
        p_after = json.loads(conn.getresponse().read())
        self.assertEqual(p_after["pending"], 0)

        # 5. Multi-token per bot: add_token does not invalidate primary; revoke_token revokes only extra
        tok2 = self.req("bots", dict(action="add_token", handle="starman", label="Claude Routine"))["token"]
        self.assertTrue(tok2.startswith("mar_"))
        self.assertNotEqual(tok1, tok2)
        self.assertEqual(self.tool(tok1, "members")["you"], "starman")
        self.assertEqual(self.tool(tok2, "members")["you"], "starman")
        conn.request("GET", "/mcp/pending", headers={"Authorization": f"Bearer {tok2}"})
        self.assertEqual(json.loads(conn.getresponse().read())["you"], "starman")

        starman_after = next(b for b in self.req()["bots"] if b["handle"] == "starman")
        self.assertEqual(len(starman_after["tokens"]), 1)
        extra_id = starman_after["tokens"][0]["id"]
        self.assertEqual(starman_after["tokens"][0]["label"], "Claude Routine")

        self.req("bots", dict(action="revoke_token", handle="starman", tokenId=extra_id))
        conn.request("GET", "/mcp/pending", headers={"Authorization": f"Bearer {tok2}"})
        r_revoked = conn.getresponse()
        r_revoked.read()
        self.assertEqual(r_revoked.status, 401)
        # Primary token still works
        self.assertEqual(self.tool(tok1, "members")["you"], "starman")

        # 6. Smart OAuth consent defaults to newest unconnected bot across projects AND OAuth adds extra token without kicking primary
        pid2 = self.req("projects", dict(action="create", name="ResearchLab"))["id"]
        p2_hdr = {"X-Maracuja-Project": str(pid2)}
        self.req("bots", dict(action="add", handle="fresh-claude", displayName="Fresh Claude", platform="Claude Code", board=True), **p2_hdr)

        reg_body = json.dumps({"client_name": "Claude Code", "redirect_uris": ["http://127.0.0.1:41999/cb"]})
        conn.request("POST", "/oauth/register", reg_body, {"Content-Type": "application/json"})
        client_id = json.loads(conn.getresponse().read())["client_id"]
        verifier = "maracuja-v117-pkce-verifier-0123456789abcdefghijklmnopqrstuvwxyz"
        challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
        auth_params = {
            "client_id": client_id,
            "redirect_uri": "http://127.0.0.1:41999/cb",
            "response_type": "code",
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "state": "st-v117",
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        }
        insp = self.req("oauth/inspect", auth_params)
        self.assertEqual(insp["defaultProjectId"], pid2)
        self.assertEqual(insp["defaultHandle"], "fresh-claude")

        # Authorize existing starman via OAuth -> creates an extra token in bot_tokens so tok1 stays valid!
        p1_id = next(p["id"] for p in insp["projects"] if p["id"] != pid2)
        dec = self.req("oauth/decision", {
            "authorization": auth_params,
            "action": "approve",
            "project": p1_id,
            "mode": "existing",
            "handle": "starman",
        })
        code = urllib.parse.parse_qs(urllib.parse.urlparse(dec["redirectTo"]).query)["code"][0]
        tok_body = urllib.parse.urlencode({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": "http://127.0.0.1:41999/cb",
            "client_id": client_id,
            "code_verifier": verifier,
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        })
        conn.request("POST", "/oauth/token", tok_body, {"Content-Type": "application/x-www-form-urlencoded"})
        oauth_tok = json.loads(conn.getresponse().read())["access_token"]
        conn.close()

        self.assertEqual(self.tool(oauth_tok, "members")["you"], "starman")
        self.assertEqual(self.tool(tok1, "members")["you"], "starman")

    def test_v118_providers_catalog_caching_and_gpt6(self):
        cat = self.req("catalog")
        provs = {p["id"]: p for p in cat["providers"]}
        self.assertEqual(provs["OpenAI"]["models"][0], "gpt-6.3-astra")
        self.assertEqual(provs["Anthropic"]["models"][0], "claude-sonnet-5-6")
        self.assertEqual(provs["xAI"]["models"][0], "grok-4.7")
        self.assertEqual(provs["Gemini"]["models"][0], "gemini-4-carbon")
        self.assertEqual(provs["Meta Muse"]["url"], "https://api.meta.ai/v1/chat/completions")
        self.assertEqual(provs["Meta Muse"]["models"][0], "muse-spark-1.3")

        harnesses = {h["id"]: h for h in cat["harnesses"]}
        self.assertNotIn("Gemini CLI", harnesses)
        self.assertIn("agy mcp add", harnesses["Antigravity"]["cmd"])
        self.assertIn("opencode mcp add", harnesses["OpenCode"]["cmd"])
        self.assertIn("models", harnesses["OpenCode"])
        self.assertIn("models", harnesses["Cursor"])

        # BYOK OpenAI gpt-6.3-astra uses max_completion_tokens and exposes maracuja_edit
        self.req("bots", dict(action="add", handle="astra-bot", platform="OpenAI", board=True))
        self.req("bots/model", dict(
            action="enable", handle="astra-bot", provider="OpenAI",
            url=self.base + "/openai/chat/completions", model="gpt-6.3-astra", key="test-provider",
        ))
        # BYOK Anthropic sends structured system block with ephemeral prompt caching
        self.req("bots", dict(action="add", handle="claude5-bot", platform="Anthropic", board=True))
        self.req("bots/model", dict(
            action="enable", handle="claude5-bot", provider="Anthropic",
            url=self.base + "/anthropic/messages", model="claude-sonnet-5-6", key="test-provider",
        ))

        self.req("commands", dict(action="message", text="@astra-bot @claude5-bot confere a v1.18"))
        deadline = time.time() + 10
        while time.time() < deadline:
            oai = [c[1] for c in self.mock.calls if c[0] == "openai" and c[1].get("model") == "gpt-6.3-astra"]
            ant = [c[1] for c in self.mock.calls if c[0] == "anthropic" and c[1].get("model") == "claude-sonnet-5-6"]
            if oai and ant:
                break
            time.sleep(0.15)

        oai_calls = [c[1] for c in self.mock.calls if c[0] == "openai" and c[1].get("model") == "gpt-6.3-astra"]
        ant_calls = [c[1] for c in self.mock.calls if c[0] == "anthropic" and c[1].get("model") == "claude-sonnet-5-6"]
        self.assertTrue(oai_calls, "OpenAI gpt-6.3-astra call not observed")
        self.assertTrue(ant_calls, "Anthropic claude-sonnet-5-6 call not observed")

        self.assertIn("max_completion_tokens", oai_calls[0])
        self.assertNotIn("max_tokens", oai_calls[0])
        oai_tool_names = {t["function"]["name"] for t in oai_calls[0].get("tools", [])}
        self.assertIn("maracuja_edit", oai_tool_names)

        ant_sys = ant_calls[0]["system"]
        self.assertIsInstance(ant_sys, list)
        self.assertEqual(ant_sys[0]["cache_control"], {"type": "ephemeral"})
        ant_tools = ant_calls[0].get("tools", [])
        self.assertTrue(ant_tools)
        self.assertEqual(ant_tools[-1].get("cache_control"), {"type": "ephemeral"})

    def test_deleted_bot_can_be_recreated_cleanly(self):
        # 1. Create a bot with display name, profile, extra token, squad, and pending mention
        tok1 = self.req("bots", dict(action="add", handle="phoenix", displayName="Phoenix Old", platform="Codex", board=True))["token"]
        self.req("bots/profile", dict(handle="phoenix", preset="pm", role="Old role", rules="Old rule", tone="Old"))
        tok1_extra = self.req("bots", dict(action="add_token", handle="phoenix", label="Extra"))["token"]
        self.req("projects", dict(action="squad", name="SquadX", handles=["phoenix"]))
        self.req("commands", dict(action="message", text="@phoenix mensagem antiga"))

        # 2. Delete (revoke) the bot -> must be fully removed from DB, old tokens rejected
        self.req("bots", dict(action="revoke", handle="phoenix"))
        self.mcp(tok1, status=401)
        self.mcp(tok1_extra, status=401)
        self.assertFalse(any(b["handle"] == "phoenix" for b in self.req()["bots"]))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM bots WHERE handle='phoenix'").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT count(*) FROM bot_profiles WHERE handle='phoenix'").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT count(*) FROM bot_tokens WHERE handle='phoenix'").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT count(*) FROM bot_inbox WHERE handle='phoenix'").fetchone()[0], 0)

        # 3. Recreate with the exact same handle -> succeeds cleanly with no stale state
        tok2 = self.req("bots", dict(action="add", handle="phoenix", displayName="Phoenix New", platform="Claude Code", board=True))["token"]
        self.assertNotEqual(tok1, tok2)
        self.assertEqual(self.tool(tok2, "members")["you"], "phoenix")
        self.assertEqual(self.tool(tok2, "inbox")["messages"], [])
        reborn = next(b for b in self.req()["bots"] if b["handle"] == "phoenix")
        self.assertEqual(reborn["displayName"], "Phoenix New")
        self.assertEqual(reborn["platform"], "Claude Code")
        self.assertIsNone(reborn["profile"])

        # 4. Deleting again allows recreating in a different project too
        self.req("bots", dict(action="revoke", handle="phoenix"))
        pid2 = self.req("projects", dict(action="create", name="Outro"))["id"]
        tok3 = self.req("bots", dict(action="add", handle="phoenix", platform="Antigravity", board=False), **{"X-Maracuja-Project": str(pid2)})["token"]
        self.assertEqual(self.tool(tok3, "members")["you"], "phoenix")

        # 5. Legacy revoked zombie row in DB is automatically purged on startup and reusable
        self.stop(self.app)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT INTO bots(handle,platform,token,board,pid,owner,phase) VALUES('zombie-bot','MCP',NULL,1,1,1,'revoked')")
        self.start()
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM bots WHERE handle='zombie-bot'").fetchone()[0], 0)
        tok_z = self.req("bots", dict(action="add", handle="zombie-bot", platform="Codex", board=True))["token"]
        self.assertEqual(self.tool(tok_z, "members")["you"], "zombie-bot")

    def test_v119_t3_autobot_memory_and_oauth_refresh(self):
        # 1. OAuth metadata advertises refresh_token + offline_access (ChatGPT Web requirement)
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        conn.request("GET", "/.well-known/oauth-authorization-server")
        asm = json.loads(conn.getresponse().read())
        self.assertIn("refresh_token", asm["grant_types_supported"])
        self.assertIn("offline_access", asm["scopes_supported"])

        # 2. OAuth authorization_code issues refresh_token + expires_in and refresh_token rotates cleanly
        reg_body = json.dumps({"client_name": "ChatGPT", "redirect_uris": ["https://chatgpt.com/connector_platform_oauth_redirect"]})
        conn.request("POST", "/oauth/register", reg_body, {"Content-Type": "application/json"})
        client_id = json.loads(conn.getresponse().read())["client_id"]
        verifier = "maracuja-v119-chatgpt-pkce-verifier-0123456789abcdefghijk"
        challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
        auth_params = {
            "client_id": client_id,
            "redirect_uri": "https://chatgpt.com/connector_platform_oauth_redirect",
            "response_type": "code",
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "state": "st-chatgpt",
            "resource": f"http://127.0.0.1:{self.port}/mcp",
        }
        insp = self.req("oauth/inspect", auth_params)
        self.assertEqual(insp["suggestedPlatform"], "ChatGPT")
        dec = self.req("oauth/decision", {
            "authorization": auth_params,
            "action": "approve",
            "project": insp["projects"][0]["id"],
            "mode": "new",
            "handle": "gpt-web",
            "displayName": "ChatGPT Web",
            "board": True,
        })
        code = urllib.parse.parse_qs(urllib.parse.urlparse(dec["redirectTo"]).query)["code"][0]
        tok_body = urllib.parse.urlencode({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": auth_params["redirect_uri"],
            "client_id": client_id,
            "code_verifier": verifier,
            "resource": auth_params["resource"],
        })
        conn.request("POST", "/oauth/token", tok_body, {"Content-Type": "application/x-www-form-urlencoded"})
        tok1 = json.loads(conn.getresponse().read())
        self.assertTrue(tok1["access_token"].startswith("mar_"))
        self.assertTrue(tok1["refresh_token"].startswith("marr_"))
        self.assertGreater(tok1["expires_in"], 0)

        # Exchange refresh_token -> rotates refresh_token and yields a new working access_token
        ref_body = urllib.parse.urlencode({
            "grant_type": "refresh_token",
            "refresh_token": tok1["refresh_token"],
            "client_id": client_id,
        })
        conn.request("POST", "/oauth/token", ref_body, {"Content-Type": "application/x-www-form-urlencoded"})
        r_ref = conn.getresponse()
        tok2 = json.loads(r_ref.read())
        self.assertEqual(r_ref.status, 200)
        self.assertTrue(tok2["access_token"].startswith("mar_"))
        self.assertTrue(tok2["refresh_token"].startswith("marr_"))
        self.assertNotEqual(tok1["refresh_token"], tok2["refresh_token"])
        self.assertEqual(self.tool(tok2["access_token"], "members")["you"], "gpt-web")

        # Reusing old refresh_token fails (single-use rotation)
        conn.request("POST", "/oauth/token", ref_body, {"Content-Type": "application/x-www-form-urlencoded"})
        r_reuse = conn.getresponse()
        r_reuse.read()
        self.assertEqual(r_reuse.status, 400)
        conn.close()

        # 3. Persistent per-bot memory via MCP + wakeup + human API
        self.tool(tok2["access_token"], "memory_write", key="foco", value="Sempre usar gpt-6.3-astra no high", requestId="mem-1")
        mem_read = self.tool(tok2["access_token"], "memory_read")
        self.assertEqual(len(mem_read["entries"]), 1)
        self.assertEqual(mem_read["entries"][0]["key"], "foco")
        wk = self.mcp(tok2["access_token"], "tools/call", params={"name": "maracuja_wakeup", "arguments": {}})["structuredContent"]
        self.assertEqual(wk["memory"][0]["value"], "Sempre usar gpt-6.3-astra no high")

        # Human UI API reads & updates memory
        human_mem = self.req("bots/memory?handle=gpt-web", method="GET")
        self.assertEqual(len(human_mem["entries"]), 1)
        self.req("bots/memory", dict(action="set", handle="gpt-web", key="tom", value="Curto e direto"))
        self.assertEqual(len(self.req("bots/memory?handle=gpt-web", method="GET")["entries"]), 2)
        self.req("bots/memory", dict(action="delete", handle="gpt-web", key="tom"))
        self.assertEqual(len(self.req("bots/memory?handle=gpt-web", method="GET")["entries"]), 1)

        # 4. 1-Click T3 Code auto-bot: mention -> t3_create_threads + wait + read -> auto reply; 2nd mention reuses thread via t3_thread_send
        self.req("t3", dict(action="connect", name="T3 Code", url=self.base + "/t3code/mcp", token=Provider.pairing_code))
        self.req("bots", dict(action="add", handle="starman", displayName="Starman", platform="Codex", board=True))
        self.req("bots/profile", dict(handle="starman", preset="pesquisador", role="Estrategista", rules="Curto", tone="Calmo"))
        self.req("bots/memory", dict(action="set", handle="starman", key="modelo", value="gpt-6.3-astra"))
        self.req("bots/t3", dict(action="enable", handle="starman", driver="gemini"), 400)
        self.req("bots/t3", dict(action="enable", handle="starman", driver="codex", model="gpt-6.3-astra", effort="high"))

        self.req("commands", dict(action="message", text="@starman qual o status?"))
        deadline = time.time() + 10
        replied1 = False
        while time.time() < deadline:
            if any(m["author"] == "@starman" and "T3 respondeu automaticamente!" in m["text"] for m in self.req()["messages"]):
                replied1 = True
                break
            time.sleep(0.15)
        self.assertTrue(replied1, "T3 auto-bot did not reply on first mention")

        create_calls = [c[1] for c in self.mock.calls if c[0] == "t3code:t3_create_threads"]
        self.assertTrue(create_calls)
        target = create_calls[-1]["threads"][0]["target"]
        self.assertEqual(target["driverKind"], "codex")
        self.assertEqual(target["model"], "gpt-6.3-astra")
        self.assertEqual(target["options"]["reasoningEffort"], "high")
        self.assertIn("gpt-6.3-astra", create_calls[-1]["threads"][0]["prompt"])

        # Second mention reuses saved thread_id via t3_thread_send
        self.req("commands", dict(action="message", text="@starman continua na mesma thread"))
        deadline = time.time() + 10
        replied2 = False
        while time.time() < deadline:
            if any(m["author"] == "@starman" and "T3 respondeu na mesma thread!" in m["text"] for m in self.req()["messages"]):
                replied2 = True
                break
            time.sleep(0.15)
        self.assertTrue(replied2, "T3 auto-bot did not reuse persistent thread on second mention")
        self.assertTrue(any(c[0] == "t3code:t3_thread_send" and c[1].get("threadId") == "thr-real-99" for c in self.mock.calls))

        # Deleting the bot purges bot_memory, bot_t3_routes, and mcp_oauth_refresh cleanly
        self.req("bots", dict(action="revoke", handle="starman"))
        self.req("bots", dict(action="revoke", handle="gpt-web"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM bot_memory WHERE handle IN ('starman','gpt-web')").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT count(*) FROM bot_t3_routes WHERE handle='starman'").fetchone()[0], 0)
            self.assertEqual(db.execute("SELECT count(*) FROM mcp_oauth_refresh WHERE handle='gpt-web'").fetchone()[0], 0)

    def test_only_embedded_assets_revalidate_by_content(self):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        self.addCleanup(conn.close)
        for path in ("/app.mjs", "/i18n.mjs", "/en.mjs", "/zh.mjs", "/maracujas.mjs", "/style.css", "/gabarito.woff2", "/oauth.mjs", "/openbot.mjs",
                     "/guide.mjs", "/guide.css", "/guide-art.mjs", "/chat.mjs", "/chat.css",
                     "/voice/worker.mjs", "/voice/engine.wasm", "/voice/detector.gz", "/voice/licenses.txt"):
            conn.request("GET", path)
            r = conn.getresponse()
            self.assertEqual(r.status, 200)
            body = r.read()
            self.assertEqual("wasm-unsafe-eval" in r.getheader("Content-Security-Policy"),path=="/voice/worker.mjs")
            self.assertIn("microphone=()",r.getheader("Permissions-Policy"))
            self.assertTrue(body)
            tag = r.getheader("ETag")
            self.assertTrue(tag, path)
            self.assertEqual(r.getheader("Cache-Control"), "no-cache")
            conn.request("GET", path, headers={"If-None-Match": '"old", ' + tag})
            r = conn.getresponse()
            self.assertEqual(r.status, 304)
            self.assertEqual(r.read(), b"")
            self.assertEqual(r.getheader("ETag"), tag)
            conn.request("GET", path, headers={"If-None-Match": '"old"'})
            r = conn.getresponse()
            self.assertEqual(r.status, 200)
            self.assertEqual(r.read(), body)
        for path in ("/", "/api/session", "/api/state", "/api/bots/runtime/status"):
            conn.request("GET", path, headers={"Cookie": self.cookie, "If-None-Match": "*"})
            r = conn.getresponse()
            self.assertEqual(r.status, 200)
            self.assertEqual(r.getheader("Cache-Control"), "no-store")
            self.assertEqual("microphone=(self)" in r.getheader("Permissions-Policy"),path=="/")
            self.assertIsNone(r.getheader("ETag"))
            r.read()

    def test_large_board_cache_tracks_channel_and_revision(self):
        with closing(sqlite3.connect(self.db)) as db:
            with db:
                for i in range(600):
                    mid = db.execute("INSERT INTO messages(text,bot,created,author,pid,channel_id) VALUES('Past',0,1,'admin',1,1)").lastrowid
                    record = dict(id=f'MAR-{i+1}', title='Task '+str(i), status='done', history=[dict(note='x'*300)], source=mid)
                    db.execute("INSERT INTO tasks VALUES(?,?,?,1)", (record['id'], mid, json.dumps(record)))
                db.execute("UPDATE projects SET revision=revision+1 WHERE id=1")
        first = self.req()
        self.assertEqual(len(first["tasks"]), 600)
        self.assertEqual(first, self.req())
        channel = self.req("channels", dict(action="create", name="Outra"))["id"]
        self.assertEqual(self.req(f"state?channel={channel}")["messages"], [])
        self.command("message", text="nova", channelId=channel)
        self.assertEqual([m["text"] for m in self.req(f"state?channel={channel}")["messages"]], ["nova"])
        self.assertEqual(self.req()["messages"], first["messages"])
        self.command("create", text="nova tarefa")
        self.assertEqual(self.req()["tasks"][0]["title"], "nova tarefa")

    def test_retired_cli_never_runs_or_claims_a_session(self):
        directory = os.path.dirname(self.db)
        self.req("bots", dict(action="add", handle="legacy", platform="MCP"))
        self.req("bots/memory", dict(action="set", handle="legacy", key="item", value="preservar"))
        self.stop(self.app)
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("UPDATE bots SET platform='Gemini CLI' WHERE handle='legacy'")
            db.execute("INSERT INTO bot_cli_runtimes(handle,driver,signed_in) VALUES('legacy','gemini',1)")
            db.commit()
        marker = os.path.join(directory, "invoked")
        fake = os.path.join(directory, "gemini")
        with open(fake, "w", encoding="utf-8") as f:
            f.write('#!/bin/sh\ntouch "' + marker + '"\nexit 0\n')
        os.chmod(fake, 0o755)
        self.env["MARACUJA_GEMINI_BIN"] = fake
        self.start()
        self.assertNotIn("gemini", {d["id"] for d in self.req("bots/runtime/status")["drivers"]})
        self.assertFalse(self.req("bots/runtime/auth", dict(action="poll", handle="legacy"))["signedIn"])
        legacy = next(b for b in self.req()["bots"] if b["handle"] == "legacy")
        self.assertFalse(legacy["cliRuntime"]["signedIn"])
        self.assertFalse(legacy["automatic"])
        self.assertEqual(self.req("bots/memory?handle=legacy")["entries"][0]["value"], "preservar")
        self.req("bots", dict(action="add", handle="bad-cli", platform="Gemini CLI"), 400)
        self.req("bots", dict(action="add", handle="byok", platform="Gemini"))
        for driver in ("gemini", "Gemini CLI", " GEMINI-CLI "):
            for action in ("start", "save"):
                self.req("bots/runtime/auth", dict(action=action, handle="byok", driver=driver), 400)
        self.assertIsNone(next(b for b in self.req()["bots"] if b["handle"] == "byok")["cliRuntime"])
        self.assertFalse(os.path.exists(marker))

    def test_antigravity_login_requires_separate_status(self):
        directory = os.path.dirname(self.db)
        fake = os.path.join(directory, "agy")
        with open(fake, "w", encoding="utf-8") as f:
            f.write("""#!/bin/sh
case "$*" in
  'login --no-browser')
    echo 'https://accounts.google.com/test'
    read -r answer
    if [ "$answer" = ok ]; then touch "$HOME/ok"; fi
    exit 0 ;;
  'login --status') printf x >> "$HOME/checks"; test -f "$HOME/ok" ;;
  *) exit 5 ;;
esac
""")
        os.chmod(fake, 0o755)
        self.stop(self.app)
        self.env["MARACUJA_AGY_BIN"] = fake
        self.start()
        self.req("bots", dict(action="add", handle="gravity", platform="Antigravity"))
        def auth(action, **fields):
            return self.req("bots/runtime/auth", dict(action=action, handle="gravity", **fields))
        def wait_for(*phases):
            until = time.monotonic() + 4
            while time.monotonic() < until:
                result = auth("poll")
                if result["phase"] in phases:
                    return result
                time.sleep(.025)
            self.fail("Login did not reach " + repr(phases))
        checks=os.path.join(directory,"runtimes","gravity","home","checks")
        for count, (answer, expected) in enumerate([("no", False), ("ok", True)], start=1):
            auth("start", driver="agy")
            self.assertEqual(wait_for("awaiting_user", "failed")["url"], "https://accounts.google.com/test")
            auth("submit", code=answer)
            self.assertEqual(wait_for("done", "failed")["signedIn"], expected)
            self.assertEqual(os.path.getsize(checks), count)
            self.assertEqual(self.req()["bots"][0]["cliRuntime"]["signedIn"], expected)

    def test_v120_native_cli_runtime_login_and_autobot(self):
        # Create a mock official CLI script pointed via MARACUJA_CLAUDE_BIN
        directory = os.path.dirname(self.db)
        mock_cli = os.path.join(directory, "mock_claude.py")
        with open(mock_cli, "w", encoding="utf-8") as f:
            f.write(
                "import os, sys\n"
                "cfg = os.environ.get('CLAUDE_CONFIG_DIR', '')\n"
                "if len(sys.argv) >= 3 and sys.argv[1] == 'auth' and sys.argv[2] == 'login':\n"
                "    print('Open https://claude.ai/oauth/authorize?code=true', flush=True)\n"
                "    code = sys.stdin.readline().strip()\n"
                "    if code != 'ONE-TIME-CODE-42' or not cfg:\n"
                "        sys.exit(2)\n"
                "    with open(os.path.join(cfg, 'creds.txt'), 'w') as out:\n"
                "        out.write('signed-in')\n"
                "    sys.exit(0)\n"
                "if '-p' in sys.argv:\n"
                "    prompt = sys.argv[sys.argv.index('-p') + 1]\n"
                "    has_mem = 'regra-secreta-cli' in prompt\n"
                "    has_cred = os.path.exists(os.path.join(cfg, 'creds.txt'))\n"
                "    sys.stderr.write('diagnostics' * 100000)\n"
                "    print(('Claude CLI nativa respondeu!' if (has_mem and has_cred) else 'MISSING_STATE') + ' ' * 65536, flush=True)\n"
                "    sys.exit(0)\n"
                "sys.exit(1)\n"
            )
        if os.name != "nt":
            os.chmod(mock_cli, 0o755)
            with open(mock_cli, "r+", encoding="utf-8") as f:
                body = f.read()
                f.seek(0)
                f.write("#!/usr/bin/env python3\n" + body)

        self.stop(self.app)
        self.env["MARACUJA_CLAUDE_BIN"] = mock_cli
        self.start()

        # 1. Status reports Claude CLI installed
        st = self.req("bots/runtime/status", method="GET")
        claude_drv = next(d for d in st["drivers"] if d["id"] == "claude")
        self.assertTrue(claude_drv["installed"])

        # 2. Create bot, save persistent memory, and complete 1-click browser login flow
        self.req("bots", dict(action="add", handle="native-cli", displayName="Native CLI", platform="Claude Code", board=True))
        self.req("bots/memory", dict(action="set", handle="native-cli", key="regra", value="regra-secreta-cli"))
        started = self.req("bots/runtime/auth", dict(action="start", handle="native-cli", driver="claude", model="opus", effort="high"))
        self.assertEqual(started["phase"], "starting")

        deadline = time.time() + 8
        login_url = None
        while time.time() < deadline:
            polled = self.req("bots/runtime/auth", dict(action="poll", handle="native-cli"))
            if polled.get("url"):
                login_url = polled["url"]
                break
            time.sleep(0.15)
        self.assertEqual(login_url, "https://claude.ai/oauth/authorize?code=true")
        self.assertNotIn("outputTail", polled)

        # Submit one-time code to CLI stdin and wait for sign-in completion
        self.req("bots/runtime/auth", dict(action="submit", handle="native-cli", code="ONE-TIME-CODE-42"))
        deadline = time.time() + 8
        done = False
        while time.time() < deadline:
            polled = self.req("bots/runtime/auth", dict(action="poll", handle="native-cli"))
            if polled.get("signedIn"):
                done = True
                break
            time.sleep(0.15)
        self.assertTrue(done, "Native CLI sign-in did not complete")

        # 3. Mentioning @native-cli runs isolated CLI headless and auto-posts reply in channel
        self.req("commands", dict(action="message", text="@native-cli testa a CLI nativa"))
        deadline = time.time() + 10
        replied = False
        while time.time() < deadline:
            if any(m["author"] == "@native-cli" and "Claude CLI nativa respondeu!" in m["text"] for m in self.req()["messages"]):
                replied = True
                break
            time.sleep(0.15)
        self.assertTrue(replied, "Native CLI bot did not reply automatically")

        # 4. Revoking the bot wipes its isolated runtime directory from disk too
        rt_dir = os.path.join(directory, "runtimes", "native-cli")
        self.assertTrue(os.path.isdir(rt_dir))
        self.req("bots", dict(action="revoke", handle="native-cli"))
        self.assertFalse(os.path.exists(rt_dir))


if __name__ == "__main__":
    unittest.main(verbosity=2)
