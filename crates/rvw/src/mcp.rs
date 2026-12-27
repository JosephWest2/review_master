//! Newline-delimited MCP. Modern requests are self-contained. Older
//! clients negotiate once with initialize on the same stdio pipe.
use crate::client;
use anyhow::Result;
use rvw_server::operations::{OPERATIONS, RequestJson, duplicate};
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

fn tool_reply(value: Value) -> Value {
    let mut reply = json!({"isError":value.get("error").is_some(),"content":[{"type":"text","text":value.to_string()}]});
    if value.get("error").is_none() {
        reply["structuredContent"] = value;
    }
    reply
}

fn complete(id: &Value, mut result: Value, modern: bool) -> Value {
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":{"name":"rvw","version":env!("CARGO_PKG_VERSION")}});
    }
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn transport_error(error: anyhow::Error) -> Value {
    let timed_out = error.is::<tokio::time::error::Elapsed>()
        || error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut);
    let code = if timed_out { "timeout" } else { "transport" };
    json!({"error":{"code":code,"message":error.to_string()}})
}

// Check fields defined by MCP. Custom metadata and capability extensions
// stay opaque, including their nested data.
fn client_capabilities(v: &Value) -> bool {
    let group = |key: &str, fields: &[&str]| {
        v.get(key).is_none_or(|group| {
            group.is_object()
                && fields
                    .iter()
                    .all(|&k| group.get(k).is_none_or(Value::is_object))
        })
    };
    v.is_object()
        && group("roots", &[])
        && group("sampling", &["context", "tools"])
        && group("elicitation", &["form", "url"])
        && ["extensions", "experimental"].iter().all(|&key| {
            v.get(key).is_none_or(|map| {
                map.as_object()
                    .is_some_and(|m| m.values().all(Value::is_object))
            })
        })
}

fn client_info(v: &Value) -> bool {
    let icon = |icon: &Value| {
        icon["src"].is_string()
            && icon.get("mimeType").is_none_or(Value::is_string)
            && icon
                .get("theme")
                .is_none_or(|t| matches!(t.as_str(), Some("dark" | "light")))
            && icon.get("sizes").is_none_or(|sizes| {
                sizes
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_string))
            })
    };
    v["name"].is_string()
        && v["version"].is_string()
        && ["title", "description", "websiteUrl"]
            .iter()
            .all(|&key| v.get(key).is_none_or(Value::is_string))
        && v.get("icons")
            .is_none_or(|icons| icons.as_array().is_some_and(|a| a.iter().all(icon)))
}

fn call_metadata(meta: &Value) -> bool {
    meta.is_object()
        && meta
            .get("progressToken")
            .is_none_or(|t| t.is_string() || t.is_i64() || t.is_u64())
        && meta
            .get("io.modelcontextprotocol/clientInfo")
            .is_none_or(client_info)
        && meta
            .get("io.modelcontextprotocol/clientCapabilities")
            .is_none_or(client_capabilities)
        && meta
            .get("io.modelcontextprotocol/logLevel")
            .is_none_or(|level| {
                matches!(
                    level.as_str(),
                    Some(
                        "debug"
                            | "info"
                            | "notice"
                            | "warning"
                            | "error"
                            | "critical"
                            | "alert"
                            | "emergency"
                    )
                )
            })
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
    // One discovery snapshot per stdio session, including during a rejected
    // file edit. Guidelines still go through the live operation on every call.
    let discovery = if matches!(method, "initialize" | "server/discover" | "tools/list") {
        match client::discovery().await {
            Ok(v) => v,
            Err(e) => {
                let message = format!("Cannot read daemon discovery information. {e:#}");
                return error(id, -32603, &message);
            }
        }
    } else {
        &Value::Null
    };
    let mut result = match method {
        "initialize" => {
            json!({"protocolVersion":LEGACY,"capabilities":{"tools":{}},"serverInfo":info,"instructions":discovery["instructions"]})
        }
        "server/discover" if modern => {
            json!({"supportedVersions":[VERSION,LEGACY],"capabilities":{"tools":{}},"instructions":discovery["instructions"]})
        }
        "ping" => json!({}),
        "tools/list" => {
            let tools = discovery["operations"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|tool| {
                    OPERATIONS
                        .iter()
                        .any(|op| op.mcp() && tool["name"] == op.name)
                })
                .collect::<Vec<_>>();
            json!({"tools":tools})
        }
        "tools/call" => {
            // A call after the legacy handshake may omit _meta. When present,
            // validate it before a tool can record a decision or replay a key.
            if params.get("_meta").is_some() && !call_metadata(meta) {
                return error(id, -32602, "Invalid tool call metadata");
            }
            // Both protocols run tools directly. The meaning of a continuation
            // or a task is independent of the handshake used for this call.
            if params.get("requestState").is_some()
                || params
                    .get("inputResponses")
                    .is_some_and(|v| v.as_object().is_none_or(|m| !m.is_empty()))
            {
                return error(id, -32602, "No input was requested for this tool call");
            }
            if let Some(task) = params.get("task") {
                if !task.is_object() || task.get("ttl").is_some_and(|t| !(t.is_i64() || t.is_u64()))
                {
                    return error(id, -32602, "Invalid task metadata");
                }
                return error(id, -32601, "This tool does not support tasks");
            }
            let Some(op) = OPERATIONS
                .iter()
                .find(|o| o.mcp() && params["name"] == o.name)
            else {
                return error(id, -32602, "Unknown tool");
            };
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            if !args.is_object() {
                return error(id, -32602, "Expected an arguments object");
            }
            let value = client::call(op, args, session.as_deref(), client::Interface::Mcp)
                .await
                .unwrap_or_else(transport_error);
            tool_reply(value)
        }
        _ => return error(id, -32601, "Method not found"),
    };
    // Modern discovery and tool lists are cacheable result types. Explicit
    // private, zero-lifetime metadata also distinguishes them from tool calls.
    if modern && matches!(method, "server/discover" | "tools/list") {
        result["ttlMs"] = json!(0);
        result["cacheScope"] = json!("private");
    }
    complete(id, result, modern)
}

struct Pending {
    job: tokio::task::AbortHandle,
    shutdown_reply: Option<Value>,
}

#[derive(Default)]
struct Requests {
    legacy: bool,
    jobs: JoinSet<Value>,
    active: HashMap<Value, Pending>,
}

impl Requests {
    fn failed(&mut self, failure: tokio::task::JoinError) -> Option<Value> {
        let id = self
            .active
            .iter()
            .find(|(_, p)| p.job.id() == failure.id())?
            .0
            .clone();
        let pending = self.active.remove(&id)?;
        if failure.is_cancelled() {
            return pending.shutdown_reply;
        }
        Some(error(&id, -32603, "Request task failed"))
    }

    fn accept(&mut self, line: &[u8], session: Option<String>) -> Option<Value> {
        let Ok(RequestJson {
            value: msg,
            repeated,
        }) = serde_json::from_slice(line)
        else {
            return Some(error(&Value::Null, -32700, "Parse error"));
        };
        if msg["jsonrpc"] != "2.0" || !msg["method"].is_string() {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        let Some(id) = msg.get("id").cloned() else {
            if repeated.is_none()
                && msg["method"] == "notifications/cancelled"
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
        if let Some(field) = repeated {
            // The ID passed the type and active-call checks. Only a single
            // occurrence can identify the caller. A Value kept just the last.
            #[derive(serde::Deserialize)]
            struct Envelope {
                id: RequestJson,
            }
            let id = serde_json::from_slice::<Envelope>(line)
                .map(|request| request.id.value)
                .unwrap_or(Value::Null);
            return Some(error(&id, -32602, &duplicate(&field)));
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
        let shutdown_reply = waiting.then(|| {
            let modern=!self.legacy || msg["params"]["_meta"].get("io.modelcontextprotocol/protocolVersion").is_some();
            complete(&id,tool_reply(json!({"events":[],"reviews":{},"removed":[],"cursor":msg["params"]["arguments"]["cursor"],"more":false,"timed_out":true})),modern)
        });
        let job = self.jobs.spawn(process(msg, self.legacy, session));
        self.active.insert(
            id,
            Pending {
                job,
                shutdown_reply,
            },
        );
        None
    }
}

pub async fn serve(session: Option<String>) -> Result<()> {
    let mut input = BufReader::new(io::stdin());
    let mut line = Vec::new();
    let mut oversized = false;
    let mut output = io::stdout();
    let mut calls = Requests::default();
    let mut eof = false;
    while !eof || !calls.jobs.is_empty() {
        let reply = tokio::select! {
            bytes=input.fill_buf(), if !eof=>{
                // fill_buf is cancellation safe. Discard the rest of an oversized
                // line without allocating it, then resume at the next newline.
                let bytes=bytes?;
                eof=bytes.is_empty();
                let end=bytes.iter().position(|b|*b==b'\n');
                let len=end.unwrap_or(bytes.len());
                oversized |= line.len()+len>crate::INPUT_LIMIT;
                if !oversized {line.extend_from_slice(&bytes[..len]);}
                input.consume(len+usize::from(end.is_some()));
                if !eof && end.is_none() {continue;}
                let reply=if oversized {
                    Some(error(&Value::Null,-32700,"Input line exceeds 2 MiB"))
                } else if eof && line.is_empty(){None}
                else {calls.accept(&line,session.clone())};
                line.clear();
                oversized=false;
                if eof {
                    for pending in calls.active.values().filter(|p|p.shutdown_reply.is_some()) {
                        pending.job.abort();
                    }
                }
                let Some(reply)=reply else {continue;};
                reply
            }
            done=calls.jobs.join_next_with_id(),if !calls.jobs.is_empty()=>{
                match done {
                    Some(Ok((task,reply))) if calls.active.get(&reply["id"]).is_some_and(|h|h.job.id()==task)=>{
                        calls.active.remove(&reply["id"]);reply
                    }
                    Some(Err(e))=>{let Some(reply)=calls.failed(e) else {continue;};reply}
                    _=>continue
                }
            }
        };
        output.write_all(format!("{reply}\n").as_bytes()).await?;
        output.flush().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn an_object_is_never_a_request_id() {
        let mut calls = Requests::default();
        for extra in ["", r#","params":{},"params":{}"#] {
            let line = format!(
                r#"{{"jsonrpc":"2.0","method":"ping","id":{{"$serde_json::private::RawValue":"27"}}{extra}}}"#
            );
            let reply = calls.accept(line.as_bytes(), None).unwrap();
            assert_eq!(reply.get("id"), Some(&Value::Null));
            assert_eq!(reply["error"]["code"], -32600);
            assert!(calls.active.is_empty());
        }
    }

    #[tokio::test]
    async fn malformed_siblings_cannot_answer_an_active_decision() {
        for legacy in [false, true] {
            let mut calls = Requests {
                legacy,
                ..Requests::default()
            };
            for id in [json!(27), json!("decision")] {
                let mut params = json!({"name":"record_review_decision","arguments":{
                    "review_id":"rv_1","revision":1,"option":"approve","close":true}});
                if !legacy {
                    params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":VERSION,
                        "io.modelcontextprotocol/clientCapabilities":{}});
                }
                let good = json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":params});
                // Stay in this turn of the current-thread runtime so the decision
                // is guaranteed to be active while the next lines are parsed.
                assert!(calls.accept(good.to_string().as_bytes(), None).is_none());
                let job = calls.active[&id].job.id();
                for fields in [
                    format!(r#""id":31,"i\u0064":{id}"#),
                    format!(r#""id":{id},"par\u0061ms":{{}}"#),
                    format!(r#""id":{id},"id":31"#),
                    r#""id":31,"id":{"bad":1}"#.into(),
                    r#""id":false,"params":{}"#.into(),
                ] {
                    let bad = format!(
                        r#"{{"jsonrpc":"2.0",{fields},"method":"tools/call","params":{{"name":"withdraw_review","arguments":{{"review_id":"rv_2"}}}}}}"#
                    );
                    let reply = calls.accept(bad.as_bytes(), None).unwrap();
                    assert_eq!(reply.get("id"), Some(&Value::Null), "{reply}");
                    assert!(reply.get("error").is_some());
                    assert_eq!(calls.active[&id].job.id(), job);
                }
            }
            assert_eq!(calls.jobs.len(), 2);
        }
    }

    #[tokio::test]
    async fn panic_answers_the_right_request_and_transport_errors_are_distinct() {
        let mut calls = Requests::default();
        let job = calls.jobs.spawn(async { panic!("test") });
        calls.active.insert(
            json!(7),
            Pending {
                job,
                shutdown_reply: None,
            },
        );
        let failure = calls.jobs.join_next().await.unwrap().unwrap_err();
        let reply = calls.failed(failure).unwrap();
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["error"]["code"], -32603);
        assert!(calls.active.is_empty());
        for (kind, code) in [
            (std::io::ErrorKind::TimedOut, "timeout"),
            (std::io::ErrorKind::ConnectionReset, "transport"),
        ] {
            assert_eq!(
                transport_error(std::io::Error::from(kind).into())["error"]["code"],
                code
            );
        }
    }
}
