//! Newline-delimited MCP. Modern requests are self-contained. Older
//! clients negotiate once with initialize on the same stdio pipe.
use crate::client;
use anyhow::Result;
use rvw_server::operations::{Action, GUIDANCE, OPERATIONS};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::{
    io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader},
    task::JoinSet,
};

const VERSION: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

async fn process(request: Value, legacy: bool, session: Option<String>) -> Value {
    let id = &request["id"];
    let method = request["method"].as_str().unwrap_or_default();
    let params = &request["params"];
    let info = json!({"name":"rvw","version":env!("CARGO_PKG_VERSION")});
    let meta = &params["_meta"];
    let modern = method != "initialize"
        && (!legacy
            || meta
                .get("io.modelcontextprotocol/protocolVersion")
                .is_some());
    if modern {
        let version = &meta["io.modelcontextprotocol/protocolVersion"];
        if !version.is_string() || !meta["io.modelcontextprotocol/clientCapabilities"].is_object() {
            return error(
                id,
                -32602,
                "Supply protocolVersion and clientCapabilities in _meta",
            );
        }
        if version != VERSION {
            let mut e = error(id, -32022, "Unsupported protocol version");
            e["error"]["data"] = json!({"supported":[VERSION,LEGACY],"requested":version});
            return e;
        }
    }
    let mut result = match method {
        "initialize" => {
            json!({"protocolVersion":LEGACY,"capabilities":{"tools":{}},"serverInfo":info,"instructions":GUIDANCE})
        }
        "server/discover" if modern => {
            json!({"supportedVersions":[VERSION,LEGACY],"capabilities":{"tools":{}},"instructions":GUIDANCE})
        }
        "ping" => json!({}),
        "tools/list" => {
            json!({"tools":OPERATIONS.iter().filter(|o|o.action!=Action::Gate).map(|o|o.tool()).collect::<Vec<_>>()})
        }
        "tools/call" => {
            let Some(op) = OPERATIONS
                .iter()
                .find(|o| o.action != Action::Gate && params["name"] == o.name)
            else {
                return error(id, -32602, "Unknown tool");
            };
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            if !args.is_object() {
                return error(id, -32602, "Expected an arguments object");
            }
            let value = client::call(op, args, session.as_deref())
                .await
                .unwrap_or_else(|e| json!({"error":{"code":"invalid","message":e.to_string()}}));
            let mut reply = json!({"isError":value.get("error").is_some(),"content":[{"type":"text","text":value.to_string()}]});
            if value.get("error").is_none() {
                reply["structuredContent"] = value;
            }
            reply
        }
        _ => return error(id, -32601, "Method not found"),
    };
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":info});
    }
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

struct Pending {
    job: tokio::task::AbortHandle,
    waiting: bool,
}

#[derive(Default)]
struct Requests {
    legacy: bool,
    jobs: JoinSet<Value>,
    active: HashMap<Value, Pending>,
}

impl Requests {
    fn accept(&mut self, line: &str, session: Option<String>) -> Option<Value> {
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            return Some(error(&Value::Null, -32700, "Parse error"));
        };
        if msg["jsonrpc"] != "2.0" || !msg["method"].is_string() {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        let Some(id) = msg.get("id").cloned() else {
            if msg["method"] == "notifications/cancelled"
                && let Some(call) = self.active.remove(&msg["params"]["requestId"])
            {
                call.job.abort();
            }
            return None;
        };
        if !(id.is_string() || id.is_i64() || id.is_u64()) || self.active.contains_key(&id) {
            return Some(error(
                &Value::Null,
                -32600,
                "Invalid or duplicate request id",
            ));
        }
        if self.active.len() >= 64 {
            return Some(error(&id, -32603, "Too many concurrent requests"));
        }
        if msg["method"] == "initialize" {
            if !msg["params"]["protocolVersion"].is_string()
                || !msg["params"]["capabilities"].is_object()
                || !msg["params"]["clientInfo"].is_object()
            {
                return Some(error(
                    &id,
                    -32602,
                    "Expected protocolVersion, capabilities and clientInfo",
                ));
            }
            self.legacy = true;
        }
        let waiting = msg["method"] == "tools/call" && msg["params"]["name"] == "wait_for_feedback";
        let job = self.jobs.spawn(process(msg, self.legacy, session));
        self.active.insert(id, Pending { job, waiting });
        None
    }
}

pub async fn serve(session: Option<String>) -> Result<()> {
    let mut input = BufReader::new(io::stdin()).lines();
    let mut output = io::stdout();
    let mut calls = Requests::default();
    let mut eof = false;
    while !eof || !calls.jobs.is_empty() {
        let reply = tokio::select! {
            line=input.next_line(), if !eof=>{
                let Some(line)=line? else{
                    eof=true;
                    for pending in calls.active.values().filter(|p|p.waiting) {
                        pending.job.abort();
                    }
                    continue
                };
                let Some(reply)=calls.accept(&line,session.clone()) else{continue};
                reply
            }
            done=calls.jobs.join_next_with_id(),if !calls.jobs.is_empty()=>{
                match done {
                    Some(Ok((task,reply))) if calls.active.get(&reply["id"]).is_some_and(|h|h.job.id()==task)=>{
                        calls.active.remove(&reply["id"]);reply
                    }
                    Some(Err(e))=>{calls.active.retain(|_,h|h.job.id()!=e.id());continue}
                    _=>continue
                }
            }
        };
        output.write_all(format!("{reply}\n").as_bytes()).await?;
        output.flush().await?;
    }
    Ok(())
}
