// openbot.run — incoming MCP grants. No Team API session or chat history.
use super::*;

const DENIED: &str =
    "OpenBot recusou a chamada. Confira a permissão Tasks, os agentes e a cota da conexão.";
const PENDING: &str =
    "A tarefa pode continuar no OpenBot. Confira o resultado lá antes de reenviar.";
const UNAVAILABLE: &str = "Agente não autorizado ou removido. Confira a seleção em MCP access.";

pub(super) struct OpenBot {
    url: String,
    key: String,
    agent: String,
    grok: String,
}
impl OpenBot {
    pub(super) fn load() -> std::result::Result<Self, String> {
        Ok(Self {
            url: endpoint("OPENBOT_MCP_URL", "")?,
            key: env_value("OPENBOT_MCP_KEY"),
            agent: env_value("OPENBOT_MCP_AGENT_ID"),
            grok: env_value("GROK_OPENBOT_AGENT_ID"),
        })
    }
    pub(super) fn selected(&self, name: &str) -> bool {
        match name {
            "OpenBot" => !self.url.is_empty() || !self.key.is_empty() || !self.agent.is_empty(),
            "GrokBot" => !self.grok.is_empty(),
            _ => false,
        }
    }
    fn target(&self, name: &str) -> &str {
        if name == "GrokBot" {
            &self.grok
        } else {
            &self.agent
        }
    }
    pub(super) fn ready(&self, name: &str) -> bool {
        !self.url.is_empty() && !self.key.is_empty() && valid_id(self.target(name))
    }
    async fn connect(&self, client: &Client) -> Reply<Session> {
        if self.url.is_empty() || self.key.is_empty() {
            return Err("Faltam a URL e a chave MCP do OpenBot.");
        }
        let mut session = Session {
            base: client
                .post(&self.url)
                .bearer_auth(&self.key)
                .header("Accept", "application/json, text/event-stream"),
            next: 1,
        };
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"maracuja","version":env!("CARGO_PKG_VERSION")}}});
        let response = session.send(init).await?;
        if let Some(id) = response.headers().get("mcp-session-id") {
            session.base = session.base.header("Mcp-Session-Id", id.clone());
        }
        let hello = read(response, Some(1)).await?;
        if hello["id"] != 1 || hello["jsonrpc"] != "2.0" || !hello["error"].is_null() {
            return Err(FORMAT);
        }
        let version = hello["result"]["protocolVersion"].as_str().ok_or(FORMAT)?;
        if !matches!(version, "2025-11-25" | "2025-06-18" | "2025-03-26") {
            return Err(FORMAT);
        }
        session.base = session.base.header("MCP-Protocol-Version", version);
        session
            .send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await?;
        Ok(session)
    }
    pub(super) async fn list(&self, client: &Client) -> Reply<Vec<Value>> {
        self.connect(client).await?.agents().await
    }
    pub(super) async fn check(&self, client: &Client, name: &str) -> Reply<Value> {
        let rows = self.list(client).await?;
        let agent = find_agent(&rows, self.target(name))?;
        Ok(json!({"via":"MCP","name":agent["name"],"busy":agent["busy"]}))
    }
    pub(super) async fn plan(&self, client: &Client, name: &str, prompt: &str) -> Reply<String> {
        let target = self.target(name);
        let mut session = self.connect(client).await?;
        find_agent(&session.agents().await?, target)?;
        // Only one submission. A lost reply must not trigger another paid task.
        let request_id = format!("maracuja-{:032x}", random::<u128>());
        let start = session
            .tool(
                "start_task",
                json!({"agentId":target,"text":prompt,"requestId":request_id}),
            )
            .await
            .map_err(|e| if e == DENIED { e } else { PENDING })?;
        let receipt = start["receipt"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or(PENDING)?;
        loop {
            let result = session
                .tool("wait_for_task", json!({"receipt":receipt,"seconds":20}))
                .await
                .map_err(|_| PENDING)?;
            if result["receipt"] != receipt {
                return Err(PENDING);
            }
            match result["state"].as_str() {
                Some("completed") => {
                    return content(&result["answer"])
                        .map_err(|_| "OpenBot concluiu sem texto. Confira a tarefa lá.");
                }
                Some("queued" | "starting" | "running") => {
                    tokio::time::sleep(Duration::from_millis(400)).await
                }
                Some("waiting_for_person") => {
                    return Err(
                        "O agente precisa de uma resposta sua no OpenBot. Confira a tarefa lá antes de reenviar.",
                    );
                }
                Some("cancelled" | "failed" | "interrupted") => {
                    return Err(
                        "Tarefa interrompida ou recusada no OpenBot. Confira o agente e a cota.",
                    );
                }
                _ => return Err(PENDING),
            }
        }
    }
}
fn find_agent<'a>(agents: &'a [Value], target: &str) -> Reply<&'a Value> {
    agents.iter().find(|a| a["id"] == target).ok_or(UNAVAILABLE)
}

struct Session {
    base: RequestBuilder,
    next: u8,
}
impl Session {
    async fn send(&self, body: Value) -> Reply<reqwest::Response> {
        let response = self
            .base
            .try_clone()
            .ok_or(FORMAT)?
            .json(&body)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        match response.status().as_u16() {
            200..=299 => Ok(response),
            401 | 403 => {
                Err("OpenBot recusou a chave MCP. Confira se a chave e a URL são da mesma conexão.")
            }
            404 => Err("Endereço MCP do OpenBot não encontrado. Copie a URL completa da conexão."),
            429 => Err("Limite de solicitações do OpenBot atingido."),
            503 => {
                Err("OpenBot indisponível. Confira se o servidor está ligado e conectado à conta.")
            }
            _ => Err(NETWORK),
        }
    }
    async fn tool(&mut self, name: &str, args: Value) -> Reply<Value> {
        self.next = self.next.checked_add(1).ok_or(PENDING)?;
        let req = json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":name,"arguments":args}});
        let reply = read(self.send(req).await?, Some(self.next)).await?;
        if reply["id"] != self.next || reply["jsonrpc"] != "2.0" {
            return Err(FORMAT);
        }
        let result = &reply["result"];
        if !reply["error"].is_null() || result["isError"] == true {
            return Err(if name == "send_chat_message" {
                "O OpenBot recusou o aviso. Confira Chats, o agente autorizado e a cota da conexão."
            } else {
                DENIED
            });
        }
        if result["structuredContent"].is_object() {
            return Ok(result["structuredContent"].clone());
        }
        serde_json::from_str(result["content"][0]["text"].as_str().ok_or(FORMAT)?)
            .map_err(|_| FORMAT)
    }
    async fn agents(&mut self) -> Reply<Vec<Value>> {
        let result = self.tool("list_agents", json!({})).await?;
        let agents = result["agents"].as_array().ok_or(FORMAT)?;
        Ok(agents
            .iter()
            .filter_map(|row| {
                let id = row["id"].as_str()?;
                if !valid_id(id) || row["deleting"] == true {
                    return None;
                }
                let name: String = row["name"]
                    .as_str()
                    .unwrap_or(id)
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(100)
                    .collect();
                Some(json!({"id":id,"name":name,"busy":row["busy"]==true}))
            })
            .collect())
    }
}

// Only contact the OpenBot public relay. The local mock must match the
// operator's configured endpoint exactly, and is disabled on public sites.
pub(crate) async fn discover_chats(
    client: &Client,
    url: &str,
    key: &str,
    public: bool,
) -> Reply<Vec<Value>> {
    let invalid = "Copie o endereço HTTPS público do OpenBot, sem parâmetros ou credenciais.";
    let dest = Url::parse(url).map_err(|_| invalid)?;
    let relay = dest.scheme() == "https"
        && dest.domain().is_some_and(|d| d.ends_with(".openbot.run"))
        && dest.port().is_none()
        && dest
            .path()
            .strip_prefix("/v1/mcp/")
            .is_some_and(|id| valid_id(id) && id.len() <= 128);
    let local =
        !public && dest.host_str() == Some("127.0.0.1") && env_value("OPENBOT_MCP_URL") == url;
    if !(relay || local)
        || !dest.username().is_empty()
        || dest.password().is_some()
        || dest.query().is_some()
        || dest.fragment().is_some()
    {
        return Err(invalid);
    }
    if key.is_empty() || key.len() > 2048 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Confira a chave de acesso do OpenBot.");
    }
    let ob = OpenBot {
        url: dest.to_string(),
        key: key.to_owned(),
        agent: String::new(),
        grok: String::new(),
    };
    let mut session = ob.connect(client).await?;
    let req = json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}});
    let reply = read(session.send(req).await?, Some(2)).await?;
    session.next = 2;
    let tools = reply["result"]["tools"].as_array().ok_or(FORMAT)?;
    if !tools.iter().any(|t| t["name"] == "send_chat_message") {
        return Err("Ative Chats na conexão do OpenBot para receber menções.");
    }
    if !tools.iter().any(|t| t["name"] == "list_agents") {
        return Err("Ative Tasks na conexão do OpenBot para listar os agentes autorizados.");
    }
    let agents = session.agents().await?;
    if agents.is_empty() {
        return Err("Nenhum agente disponível nessa conexão.");
    }
    Ok(agents)
}

pub(super) async fn notify_chat(
    client: &Client,
    url: &str,
    key: &str,
    agent: &str,
    text: &str,
    request_id: &str,
) -> Reply<()> {
    let ob = OpenBot {
        url: url.to_owned(),
        key: key.to_owned(),
        agent: agent.to_owned(),
        grok: String::new(),
    };
    let result = ob
        .connect(client)
        .await?
        .tool(
            "send_chat_message",
            json!({"agentId":agent,"text":text,"requestId":request_id}),
        )
        .await?;
    if result["alreadyApplied"] == true {
        return Err("O OpenBot identificou um aviso repetido. Confira o chat do agente.");
    }
    if result["messageId"].is_null() {
        return Err(FORMAT);
    }
    Ok(())
}
