//! The endpoint: the Model Context Protocol over HTTP ("Streamable HTTP"), answered a message at a time.
//!
//! A client POSTs one JSON-RPC message, or a list of them, and gets the answer as JSON. Nothing is
//! pushed to a client, so there is no stream to open and no session to keep. The endpoint listens
//! on this computer only and wants the token with every message.

use crate::Tools;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

/// The versions of the protocol the answers are good for, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// A message larger than this is not read.
const LARGEST: u64 = 8 << 20;

/// What a client is told with the first answer: how to go about a model, and that its data is the user's to share.
const INSTRUCTIONS: &str = "CIMlens is a desktop application for power system models in the Common Information Model (CIM, CGMES): \
the data of a model, the problems found in it, and the schema (standards and the user's own profiles) it is read against. \
Every tool works on the window in front. Start with model_summary. Classes and attributes go by their names as the standard writes them \
(ACLineSegment, IdentifiedObject.name) or by their IRIs; describe_schema and search_schema say what the standard has. \
The data of a model is the user's to share, workspace by workspace. The schema, the studio and show_query work without it. \
The first tool that reads or changes the data makes CIMlens ask the user whether AI clients may work with this workspace, and waits for the answer. \
If they say no, such tools answer that the data is kept back: do not call them again for that workspace and do not ask the user to paste data. \
Write a SPARQL query instead and hand it over with show_query: it appears in the window, the user runs it and sees the answer; you are only told whether it is well-formed. \
Where the data is shared, objects go by their mRID: use query (SPARQL) for questions across many objects, get_object for one, list_problems for what is wrong. \
Changes are made in the open window, where the user sees them and can undo them; nothing is written to a file unless an export tool is called.";

/// A running endpoint. It stops when this is dropped.
pub struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What the endpoint goes by.
pub struct Serving {
    pub tools: Arc<dyn Tools>,
    pub token: String,
    pub name: String,
    pub version: String,
}

/// Listen on `port` of this computer and answer until the result is dropped.
pub fn start(port: u16, serving: Serving) -> Result<Running, String> {
    let server = Server::http(("127.0.0.1", port)).map_err(|e| format!("Port {port} cannot be listened on: {e}"))?;
    let stop = Arc::new(AtomicBool::new(false));
    let serving = Arc::new(serving);
    let thread = std::thread::Builder::new()
        .name("mcp".into())
        .spawn({
            let stop = stop.clone();
            move || {
                while !stop.load(Ordering::SeqCst) {
                    match server.recv_timeout(Duration::from_millis(200)) {
                        Ok(Some(request)) => {
                            // A tool may take its time; the next message does not wait for it.
                            let serving = serving.clone();
                            let _ = std::thread::Builder::new().name("mcp-message".into()).spawn(move || handle(request, &serving));
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Running { stop, thread: Some(thread) })
}

fn header<'r>(request: &'r Request, name: &'static str) -> Option<&'r str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

/// Whether a page that says where it is from may talk to the endpoint: only one of this computer.
/// A client that is not a browser says nothing and is let in by its token.
fn local(origin: &str) -> bool {
    let host = origin.split("://").nth(1).unwrap_or(origin);
    let host = host.split('/').next().unwrap_or(host);
    let name = if host.starts_with('[') { host.split(']').next().unwrap_or(host).trim_start_matches('[') } else { host.split(':').next().unwrap_or(host) };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

/// Compare without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn plain(status: u16, text: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(text).with_status_code(status)
}

fn handle(mut request: Request, serving: &Serving) {
    let path = request.url().split('?').next().unwrap_or("").trim_end_matches('/').to_string();
    if path != "/mcp" {
        let _ = request.respond(plain(404, "The endpoint is /mcp"));
        return;
    }
    if header(&request, "Origin").is_some_and(|origin| !local(origin)) {
        let _ = request.respond(plain(403, "Only this computer may ask"));
        return;
    }
    let shown = header(&request, "Authorization").and_then(|v| v.strip_prefix("Bearer ").or(v.strip_prefix("bearer "))).unwrap_or("");
    if serving.token.is_empty() || !same(shown.trim(), &serving.token) {
        let _ = request.respond(plain(401, "The token is missing or not the one CIMlens shows under Settings").with_header(Header::from_bytes("WWW-Authenticate", "Bearer").unwrap()));
        return;
    }
    if *request.method() != Method::Post {
        // No stream to listen on and no session to end.
        let _ = request.respond(plain(405, "Send messages with POST").with_header(Header::from_bytes("Allow", "POST").unwrap()));
        return;
    }
    let mut body = String::new();
    if request.as_reader().take(LARGEST).read_to_string(&mut body).is_err() {
        let _ = request.respond(plain(400, "The message could not be read"));
        return;
    }
    let answer = match serde_json::from_str::<Value>(&body) {
        Ok(Value::Array(messages)) => {
            let answers: Vec<Value> = messages.iter().filter_map(|m| answer(serving, m)).collect();
            (!answers.is_empty()).then_some(Value::Array(answers))
        }
        Ok(message) => answer(serving, &message),
        Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Not JSON: {e}") } })),
    };
    let _ = match answer {
        Some(answer) => request.respond(Response::from_string(answer.to_string()).with_header(Header::from_bytes("Content-Type", "application/json").unwrap())),
        // Nothing to say to a notification: it is taken.
        None => request.respond(Response::empty(202)),
    };
}

/// The answer to one message; none to a notification or to an answer of the client's.
pub fn answer(serving: &Serving, message: &Value) -> Option<Value> {
    let method = message.get("method")?.as_str()?;
    let id = message.get("id").filter(|id| !id.is_null()).cloned();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[1]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "cimlens", "title": serving.name, "version": serving.version },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": listed(serving) })),
        "tools/call" => call(serving, &params),
        _ => Err((-32601, format!("There is no method {method}"))),
    };
    let id = id?;
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

/// The tools as a client is told of them. Whether one that works on the data runs is the user's to say, per workspace.
fn listed(serving: &Serving) -> Vec<Value> {
    serving
        .tools
        .list()
        .into_iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.about,
                "inputSchema": t.input,
                "annotations": { "title": t.title, "readOnlyHint": !t.writes, "destructiveHint": t.writes, "openWorldHint": false },
            })
        })
        .collect()
}

/// What a client can do where the data is kept from it.
const KEPT: &str = "The schema can be read (describe_schema, search_schema), the studio worked in, and a query handed to the user with show_query.";

fn call(serving: &Serving, params: &Value) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().ok_or((-32602, "A tool is called by its name".to_string()))?;
    let Some(tool) = serving.tools.list().into_iter().find(|t| t.name == name) else {
        return Err((-32602, format!("There is no tool {name}")));
    };
    let said = |text: String, failed: bool| json!({ "content": [{ "type": "text", "text": text }], "isError": failed });
    // The user is asked, the first time, by the call that wants the data; a tool that does not is told how things stand.
    let shared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serving.tools.shared(tool.data))).unwrap_or(Some(false));
    if tool.data && shared != Some(true) {
        let why = match shared {
            None => "CIMlens is asking the user whether AI clients may work with this workspace, and they have not answered yet. Tell them to look at the CIMlens window, and call the tool again once they have.",
            _ => "the user keeps the data of this workspace from AI clients. Do not ask again for this workspace.",
        };
        return Ok(said(format!("{name} works on the data of the model: {why} {KEPT}"), true));
    }
    let shared = shared == Some(true);
    let empty = json!({});
    let args = params.get("arguments").filter(|a| a.is_object()).unwrap_or(&empty);
    // A tool that fails unexpectedly says so; the endpoint goes on.
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serving.tools.call(name, args, shared)));
    Ok(match done {
        Ok(Ok(value)) => said(value.to_string(), false),
        Ok(Err(e)) => said(e, true),
        Err(_) => said(format!("{name} failed unexpectedly"), true),
    })
}
