//! The endpoint as a client meets it: over HTTP, with the token, a message at a time.

use cimlens::view::Session;
use cimlens_cimxml::fixtures::{store, EQ};
use cimlens_mcp::{input, Mcp, Tool, Tools};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The model tools on a model of the fixtures, and one tool that changes something. What the user
/// said about sharing the data is `said`; asked, they give `answer`, and `asked` counts how often.
struct Desk {
    session: Mutex<Session>,
    said: Mutex<Option<bool>>,
    /// None: they leave the question standing.
    answer: Option<bool>,
    asked: AtomicUsize,
}

impl Desk {
    fn new(said: Option<bool>, answer: Option<bool>) -> Arc<Desk> {
        Arc::new(Desk { session: Mutex::new(Session::new(store(&[("m_EQ.xml", EQ)]))), said: Mutex::new(said), answer, asked: AtomicUsize::new(0) })
    }
}

impl Tools for Desk {
    fn list(&self) -> Vec<Tool> {
        let mut all = cimlens_mcp::tools::list();
        all.push(Tool::writes("touch", "Touch", "Changes something", input(&[], &[])));
        all
    }

    fn shared(&self, ask: bool) -> Option<bool> {
        let mut said = self.said.lock().unwrap();
        if said.is_none() && ask {
            self.asked.fetch_add(1, Ordering::SeqCst);
            *said = self.answer;
        }
        *said
    }

    fn call(&self, name: &str, args: &Value, shared: bool) -> Result<Value, String> {
        if name == "touch" {
            return Ok(json!({ "touched": true }));
        }
        cimlens_mcp::tools::call(&mut self.session.lock().unwrap(), name, args, shared).unwrap_or_else(|| Err(format!("There is no tool {name}")))
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// One request, and what came back: the status and the body.
fn send(port: u16, method: &str, token: &str, more: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    (status, answer.split_once("\r\n\r\n").map_or(String::new(), |(_, body)| body.to_string()))
}

fn ask(port: u16, token: &str, method: &str, params: Value) -> Value {
    let (status, body) = send(port, "POST", token, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string());
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// What a tool said, as the JSON it wrote; an error as its text.
fn tool(port: u16, token: &str, name: &str, args: Value) -> Result<Value, String> {
    let answer = ask(port, token, "tools/call", json!({ "name": name, "arguments": args }));
    let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}")).to_string();
    if answer["result"]["isError"] == true {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

fn server(dir: &std::path::Path, desk: Arc<Desk>) -> (Mcp, u16, String) {
    std::fs::create_dir_all(dir).unwrap();
    let server = Mcp::new(desk, "CIMlens", "0.0.1");
    server.attach(dir.join("mcp.json"));
    let port = free_port();
    let status = server.set(Some(true), Some(port)).unwrap();
    assert!(status.running, "{}", status.error);
    (server, port, status.token)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cimlens-mcp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_client_is_let_in_by_the_token_and_reads_the_model() {
    let dir = scratch("reads");
    let (server, port, token) = server(&dir, Desk::new(Some(true), None));

    // Off until switched on, and the settings are kept.
    assert!(token.len() >= 32);
    let kept: Value = serde_json::from_slice(&std::fs::read(dir.join("mcp.json")).unwrap()).unwrap();
    assert_eq!((kept["enabled"].as_bool(), kept["token"].as_str()), (Some(true), Some(token.as_str())));

    // Without the token, from a page of somewhere else, or not as a message: refused.
    assert_eq!(send(port, "POST", "wrong", "", "{}").0, 401);
    assert_eq!(send(port, "POST", &token, "Origin: https://example.com\r\n", "{}").0, 403);
    assert_eq!(send(port, "POST", &token, "Origin: http://localhost:5173\r\n", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).0, 202);
    assert_eq!(send(port, "GET", &token, "", "").0, 405);

    let hello = ask(port, &token, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["serverInfo"]["name"], "cimlens");
    assert!(hello["result"]["capabilities"]["tools"].is_object());
    // A version the server does not know is answered with one it does.
    assert_eq!(ask(port, &token, "initialize", json!({ "protocolVersion": "1999-01-01" }))["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(ask(port, &token, "nonsense", json!({}))["error"]["code"], -32601);

    // Every tool is offered, and one that changes something says so.
    let tools = ask(port, &token, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"model_summary") && names.contains(&"query") && names.contains(&"touch"), "{names:?}");
    assert!(tools["result"]["tools"].as_array().unwrap().iter().all(|t| t["inputSchema"]["type"] == "object" && t["description"].as_str().is_some_and(|d| !d.is_empty())));
    let touch = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "touch").unwrap();
    assert_eq!(touch["annotations"]["readOnlyHint"], false);
    assert_eq!(tool(port, &token, "touch", json!({})).unwrap()["touched"], true);

    let summary = tool(port, &token, "model_summary", json!({})).unwrap();
    assert_eq!(summary["model"], true);
    let classes = summary["classes"].as_array().unwrap();
    assert!(!classes.is_empty(), "{summary}");
    let class = classes[0]["class"].as_str().unwrap();

    // From a class to its objects, to one of them, and back by search.
    let listed = tool(port, &token, "list_objects", json!({ "class": class })).unwrap();
    assert_eq!(listed["total"], classes[0]["objects"]);
    let id = listed["objects"][0]["id"].as_str().unwrap();
    let object = tool(port, &token, "get_object", json!({ "id": id })).unwrap();
    assert_eq!((object["id"].as_str(), object["class"].as_str()), (Some(id), Some(class)));
    assert!(object["files"][0]["attributes"].as_array().is_some_and(|a| !a.is_empty()), "{object}");
    // However the identifier is written.
    assert_eq!(tool(port, &token, "get_object", json!({ "id": format!("urn:uuid:{id}") })).unwrap()["id"], id);
    assert!(tool(port, &token, "get_object", json!({ "id": "nothing-of-the-kind" })).unwrap_err().contains("no object"));
    assert!(tool(port, &token, "get_object", json!({})).unwrap_err().contains("id is needed"));

    let counted = tool(port, &token, "query", json!({ "sparql": format!("SELECT ?x WHERE {{ ?x a cim:{class} }}") })).unwrap();
    assert_eq!(counted["rows"].as_array().unwrap().len(), classes[0]["objects"].as_u64().unwrap() as usize, "{counted}");
    assert!(counted["rows"].as_array().unwrap().iter().any(|row| row[0] == id));
    assert!(tool(port, &token, "query", json!({ "sparql": "SELECT nonsense" })).is_err());

    let problems = tool(port, &token, "list_problems", json!({})).unwrap();
    assert_eq!(problems["matching"].as_u64().unwrap() as usize, problems["problems"].as_array().unwrap().len());
    assert!(tool(port, &token, "list_changes", json!({})).unwrap()["values"].as_array().unwrap().is_empty());

    // Several messages at once are answered at once.
    let (status, body) = send(
        port,
        "POST",
        &token,
        "",
        &json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }, { "jsonrpc": "2.0", "method": "notifications/initialized" }, { "jsonrpc": "2.0", "id": 2, "method": "tools/list" }]).to_string(),
    );
    assert_eq!((status, serde_json::from_str::<Value>(&body).unwrap().as_array().map(Vec::len)), (200, Some(2)));

    // A new token shuts the old one out; switched off, nobody listens.
    let renewed = server.renew().token;
    assert_ne!(renewed, token);
    assert_eq!(send(port, "POST", &token, "", "{}").0, 401);
    assert_eq!(ask(port, &renewed, "ping", json!({}))["result"], json!({}));
    assert!(!server.set(Some(false), None).unwrap().running);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_port_that_is_taken_says_so() {
    let dir = scratch("port");
    let (server, _, _) = server(&dir, Desk::new(Some(true), None));
    // The server stays switched on for when the port is free.
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let status = server.set(None, Some(taken.local_addr().unwrap().port())).unwrap();
    assert!(status.enabled && !status.running && !status.error.is_empty(), "{status:?}");
    let _ = std::fs::remove_dir_all(dir);
}

const DATA: [&str; 7] = ["query", "get_object", "list_objects", "search_objects", "list_problems", "list_changes", "touch"];

#[test]
fn the_user_is_asked_once_by_the_first_tool_that_wants_the_data() {
    let dir = scratch("asked");
    let desk = Desk::new(None, Some(true));
    let (_server, port, token) = server(&dir, desk.clone());

    // What shows nothing of the model asks nobody and tells nothing of it.
    assert!(tool(port, &token, "search_schema", json!({ "query": "Breaker" })).unwrap()["matching"].as_u64().unwrap() > 0);
    let summary = tool(port, &token, "model_summary", json!({})).unwrap();
    assert_eq!((summary["model"].as_bool(), summary["data_shared"].as_bool()), (Some(true), Some(false)));
    for kept in ["classes", "files", "problems", "resources", "profiles", "prefixes", "changes"] {
        assert!(summary.get(kept).is_none(), "{kept} is told: {summary}");
    }
    assert_eq!(desk.asked.load(Ordering::SeqCst), 0);

    // The first tool that wants the data has the user asked; they say yes, and it runs. Nobody is asked again.
    assert!(tool(port, &token, "list_problems", json!({})).is_ok());
    assert_eq!(tool(port, &token, "touch", json!({})).unwrap()["touched"], true);
    assert_eq!(desk.asked.load(Ordering::SeqCst), 1);
    let summary = tool(port, &token, "model_summary", json!({})).unwrap();
    assert!(summary["classes"].as_array().is_some_and(|c| !c.is_empty()) && summary["files"].is_array(), "{summary}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_user_who_says_no_keeps_the_data() {
    let dir = scratch("kept");
    let desk = Desk::new(None, Some(false));
    let (_server, port, token) = server(&dir, desk.clone());
    for name in DATA {
        let refused = tool(port, &token, name, json!({ "sparql": "SELECT * WHERE { ?s ?p ?o }", "id": "x", "query": "a", "class": "Breaker" })).unwrap_err();
        assert!(refused.contains("keeps the data"), "{name}: {refused}");
    }
    // Asked once, by the first of them.
    assert_eq!(desk.asked.load(Ordering::SeqCst), 1);

    // A user who does not answer is asked again by the next call, and the client is told to wait for them.
    let quiet = Desk::new(None, None);
    let (_other, port, token) = server(&dir.join("quiet"), quiet.clone());
    assert!(tool(port, &token, "query", json!({ "sparql": "ASK { ?s ?p ?o }" })).unwrap_err().contains("not answered yet"));
    assert!(tool(port, &token, "query", json!({ "sparql": "ASK { ?s ?p ?o }" })).unwrap_err().contains("not answered yet"));
    assert_eq!(quiet.asked.load(Ordering::SeqCst), 2);
    assert_eq!(tool(port, &token, "model_summary", json!({})).unwrap()["data_shared"], false);
    // The schema is there to read all the same, and a client is told how to go about it.
    assert!(tool(port, &token, "describe_schema", json!({ "name": "Breaker" })).is_ok());
    let hello = ask(port, &token, "initialize", json!({ "protocolVersion": "2025-06-18" }));
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("show_query"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_of_an_earlier_version_are_read() {
    // What earlier versions kept beside these (scopes, a switch for changes) is dropped: the data is asked for now.
    let dir = scratch("earlier");
    std::fs::write(dir.join("mcp.json"), json!({ "enabled": false, "changes": true, "scopes": ["read", "change"], "port": 4711, "token": "t" }).to_string()).unwrap();
    let server = Mcp::new(Desk::new(None, Some(true)), "CIMlens", "0.0.1");
    let status = server.attach(dir.join("mcp.json"));
    assert_eq!((status.enabled, status.port, status.token.as_str()), (false, 4711, "t"));
    let now: Value = serde_json::from_slice(&std::fs::read(dir.join("mcp.json")).unwrap()).unwrap();
    assert!(now.get("scopes").is_none() && now.get("changes").is_none(), "{now}");
    let _ = std::fs::remove_dir_all(dir);
}
