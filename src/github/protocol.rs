use super::*;
use agents::{FORMAT, Providers, Reply, read, request};
use reqwest::RequestBuilder;

pub fn repo_name(name: &str) -> bool {
    name.split_once('/').is_some_and(|(owner, repo)| {
        (1..=39).contains(&owner.len())
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && owner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && repo.len() <= 100
            && agents::valid_id(repo)
    })
}
pub(crate) fn sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn path(s: &str) -> bool {
    s.len() <= 240 && s.split('/').all(agents::valid_id)
}
struct Session(RequestBuilder);
impl Session {
    async fn start(p: &Providers, key: &str, write: bool) -> Reply<Self> {
        let mut base = p
            .client
            .post(&p.mcp)
            .bearer_auth(key)
            .header("Accept", "application/json, text/event-stream")
            .header("X-MCP-Toolsets", "pull_requests,issues,repos,actions");
        if !write {
            base = base.header("X-MCP-Readonly", "true")
        }
        let init=request(base.try_clone().ok_or(FORMAT)?.json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"maracuja","version":env!("CARGO_PKG_VERSION")}}}))).await?;
        if let Some(id) = init.headers().get("mcp-session-id") {
            base = base.header("Mcp-Session-Id", id)
        }
        let hello = read(init, Some(1)).await?;
        if hello["id"] != 1 {
            return Err(FORMAT);
        }
        base = base.header(
            "MCP-Protocol-Version",
            hello["result"]["protocolVersion"].as_str().ok_or(FORMAT)?,
        );
        request(
            base.try_clone()
                .ok_or(FORMAT)?
                .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})),
        )
        .await?;
        Ok(Self(base))
    }
    async fn rpc(&self, id: u8, method: &str, params: Value) -> Reply<Value> {
        const UNAVAILABLE: &str = "Repositório não encontrado ou sem acesso. Confira o nome, a seleção de repositórios e a permissão de leitura de pull requests no GitHub.";
        let pulls = method == "tools/call" && params["name"] == "list_pull_requests";
        let packet = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let response = self.0.try_clone().ok_or(FORMAT)?.json(&packet).send().await;
        if pulls
            && response
                .as_ref()
                .is_ok_and(|r| matches!(r.status().as_u16(), 403 | 404))
        {
            return Err(UNAVAILABLE);
        }
        let reply = read(agents::check_response(response)?, Some(id)).await?;
        if pulls
            && reply["id"] == id
            && (reply["result"]["isError"] == true || !reply["error"].is_null())
        {
            // A private repository can produce the same 404 as a missing one.
            // Never relay raw provider errors or credentials to the browser.
            let message = reply["error"]["message"]
                .as_str()
                .or_else(|| reply["result"]["content"][0]["text"].as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ["404", "403", "not found", "forbidden", "not accessible"]
                .iter()
                .any(|s| message.contains(s))
            {
                return Err(UNAVAILABLE);
            }
        }
        if reply["id"] != id
            || reply["result"]["isError"] == true
            || !reply["error"].is_null()
            || !reply["result"].is_object()
        {
            return Err(
                "GitHub MCP recusou a operação. Confira o repositório, a revisão e as permissões.",
            );
        }
        Ok(reply["result"].clone())
    }
    async fn tool(&self, id: u8, repo: &str, name: &str, mut args: Value) -> Reply<Value> {
        let (owner, slug) = repo.split_once('/').ok_or(FORMAT)?;
        args["owner"] = json!(owner);
        args["repo"] = json!(slug);
        let result = self
            .rpc(id, "tools/call", json!({"name":name,"arguments":args}))
            .await?;
        if !result["structuredContent"].is_null() {
            let data = &result["structuredContent"];
            if let Some(inner) = data
                .get("result")
                .filter(|_| data.as_object().is_some_and(|m| m.len() == 1))
            {
                return Ok(inner.clone());
            }
            return Ok(data.clone());
        }
        let mut values = vec![];
        for part in result["content"].as_array().ok_or(FORMAT)? {
            if let Some(data) = part["resource"]["text"].as_str() {
                return Ok(json!({"content":data}));
            }
            if let Some(raw) = part["text"].as_str() {
                values.push(serde_json::from_str::<Value>(raw).unwrap_or_else(|_| json!(raw)))
            }
        }
        match values.len() {
            0 => Err(FORMAT),
            1 => Ok(values.remove(0)),
            _ => Ok(json!(values)),
        }
    }
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
pub fn operation(kind: &str, a: &Value) -> Reply<(&'static str, Value)> {
    let number = a["number"].as_u64().filter(|n| *n > 0);
    let title = field(a, "title");
    let body = field(a, "body");
    let branch = field(a, "branch");
    let base = field(a, "base");
    let file = field(a, "path");
    let head = field(a, "sha");
    let named = !title.trim().is_empty() && title.chars().count() <= 200;
    let safe = branch.starts_with("maracuja/") && path(branch);
    if body.len() > 10000 {
        return Err(FORMAT);
    }
    Ok(match kind {
        "issue" if named => (
            "issue_write",
            json!({"method":"create","title":title,"body":body}),
        ),
        "comment" if !body.trim().is_empty() => (
            "add_issue_comment",
            json!({"issue_number":number.ok_or(FORMAT)?,"body":body}),
        ),
        "branch" if safe && path(base) => {
            ("create_branch", json!({"branch":branch,"from_branch":base}))
        }
        "commit"
            if safe
                && named
                && path(file)
                && !file.to_ascii_lowercase().starts_with(".github/")
                && !body.is_empty() =>
        {
            let mut args = json!({"path":file,"message":title,"branch":branch,"content":body});
            if !head.is_empty() {
                if !sha(head) {
                    return Err(FORMAT);
                }
                args["sha"] = json!(head)
            }
            ("create_or_update_file", args)
        }
        "pr" if named && safe && path(base) => (
            "create_pull_request",
            json!({"head":branch,"base":base,"title":title,"body":body}),
        ),
        "merge" if sha(head) => (
            "merge_pull_request",
            json!({"pullNumber":number.ok_or(FORMAT)?,"expectedHeadSha":head,"merge_method":"squash"}),
        ),
        _ => {
            return Err(
                "Confira os campos. Use branches maracuja/nome e o SHA completo para merge.",
            );
        }
    })
}
pub async fn perform(p: &Providers, key: &str, repo: &str, kind: &str, a: &Value) -> Reply<()> {
    let (tool, args) = operation(kind, a)?;
    let session = Session::start(p, key, true).await?;
    if kind == "merge" {
        // Refuse legacy servers that cannot enforce an atomic head check.
        let tools = session.rpc(2, "tools/list", json!({})).await?;
        if !tools["tools"].as_array().is_some_and(|ts| {
            ts.iter().any(|t| {
                t["name"] == tool && t["inputSchema"]["properties"]["expectedHeadSha"].is_object()
            })
        }) {
            return Err("Este servidor não confirma o SHA no merge.");
        }
        let pr = session
            .tool(
                3,
                repo,
                "pull_request_read",
                json!({"method":"get","pullNumber":a["number"]}),
            )
            .await?;
        if pr["head"]["sha"] != a["sha"] || pr["state"] != "open" || pr["draft"] == true {
            return Err("PR alterado, fechado ou em rascunho. Solicite nova revisão.");
        }
    }
    let receipt = session.tool(4, repo, tool, args).await?;
    if receipt.is_null() || receipt["merged"] == false || receipt["success"] == false {
        return Err(FORMAT);
    }
    Ok(())
}
pub async fn query(p: &Providers, key: &str, repo: &str, kind: &str, a: &Value) -> Reply<Value> {
    let (tool, args) = match kind {
        "pulls" => (
            "list_pull_requests",
            json!({"state":"open","perPage":15,"fields":["number","title","head","base"]}),
        ),
        "issues" => (
            "list_issues",
            json!({"state":"OPEN","perPage":15,"fields":["number","title"]}),
        ),
        "branches" => ("list_branches", json!({"perPage":15})),
        "commits" => ("list_commits", json!({"perPage":15})),
        "actions" => (
            "actions_list",
            json!({"method":"list_workflow_runs","perPage":15}),
        ),
        "releases" => ("list_releases", json!({"perPage":15})),
        "file" if path(field(a, "path")) => {
            let mut args = json!({"path":a["path"]});
            if path(field(a, "branch")) {
                args["ref"] = json!(format!("refs/heads/{}", a["branch"].as_str().unwrap()))
            }
            ("get_file_contents", args)
        }
        _ => return Err("Consulta inválida."),
    };
    let result = Session::start(p, key, false)
        .await?
        .tool(2, repo, tool, args)
        .await?;
    if kind == "file" {
        let data = result
            .as_str()
            .or_else(|| result["content"].as_str())
            .ok_or(FORMAT)?;
        return Ok(
            json!({"repo":repo,"text":data.chars().take(32000).collect::<String>(),"sha":result["sha"],"truncated":data.chars().count()>32000}),
        );
    }
    let rows = result.as_array().or_else(|| {
        [kind, "items", "workflow_runs", "pull_requests", "results"]
            .iter()
            .find_map(|k| result[k].as_array())
    });
    let rows = match rows {
        Some(v) => v.as_slice(),
        None if result.is_object() => std::slice::from_ref(&result),
        _ => return Err(FORMAT),
    };
    let mut items = vec![];
    for row in rows.iter().take(15) {
        let number = row["number"].as_u64();
        let (title, suffix) = match kind {
            "pulls" | "issues" => (
                field(row, "title"),
                format!(
                    "{}/{}",
                    if kind == "issues" { "issues" } else { "pull" },
                    number.ok_or(FORMAT)?
                ),
            ),
            "branches" => (field(row, "name"), "branches".into()),
            "commits" => (
                row["commit"]["message"]
                    .as_str()
                    .unwrap_or(field(row, "sha")),
                format!("commit/{}", field(row, "sha")),
            ),
            "actions" => (
                row["display_title"].as_str().unwrap_or(field(row, "name")),
                format!("actions/runs/{}", row["id"].as_u64().ok_or(FORMAT)?),
            ),
            _ => (field(row, "tag_name"), "releases".into()),
        };
        if title.is_empty() {
            return Err(FORMAT);
        }
        let head = if kind == "commits" {
            field(row, "sha")
        } else {
            field(&row["head"], "sha")
        };
        items.push(json!({"number":number,"title":title.chars().take(280).collect::<String>(),"url":format!("https://github.com/{repo}/{suffix}"),"sha":head,"updated":row["updated_at"],"base":row["base"]["ref"],"status":row["conclusion"].as_str().or(row["status"].as_str())}));
    }
    Ok(json!({"repo":repo,"items":items}))
}
