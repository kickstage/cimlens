//! The endpoint as a client meets it: over HTTP, with the token, a message at a time.

use cimlens::view::Session;
use cimlens_cimxml::fixtures::{store, EQ};
use cimlens_mcp::{input, Mcp, Tool, Tools};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// The model tools on a model of the fixtures, and one tool that changes something.
struct Desk(Mutex<Session>);

impl Tools for Desk {
    fn list(&self) -> Vec<Tool> {
        let mut all = cimlens_mcp::tools::list();
        all.push(Tool::writes("touch", "Touch", "Changes something", input(&[], &[])));
        all
    }

    fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
        if name == "touch" {
            return Ok(json!({ "touched": true }));
        }
        cimlens_mcp::tools::call(&mut self.0.lock().unwrap(), name, args).unwrap_or_else(|| Err(format!("There is no tool {name}")))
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

fn server(dir: &std::path::Path, changes: bool) -> (Mcp, u16, String) {
    let desk = Arc::new(Desk(Mutex::new(Session::new(store(&[("m_EQ.xml", EQ)])))));
    let server = Mcp::new(desk, "CIMlens", "0.0.1");
    server.attach(dir.join("mcp.json"));
    let port = free_port();
    let status = server.set(Some(true), Some(changes), Some(port)).unwrap();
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
    let (server, port, token) = server(&dir, false);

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

    // What changes something is not offered, and not run, while changes are off.
    let tools = ask(port, &token, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"model_summary") && names.contains(&"query") && !names.contains(&"touch"), "{names:?}");
    assert!(tools["result"]["tools"].as_array().unwrap().iter().all(|t| t["inputSchema"]["type"] == "object" && t["description"].as_str().is_some_and(|d| !d.is_empty())));
    assert!(tool(port, &token, "touch", json!({})).unwrap_err().contains("switched off"));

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
    assert!(!server.set(Some(false), None, None).unwrap().running);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_changes_something_is_offered_once_changes_are_allowed() {
    let dir = scratch("changes");
    let (server, port, token) = server(&dir, true);
    let tools = ask(port, &token, "tools/list", json!({}));
    let touch = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "touch").expect("offered");
    assert_eq!(touch["annotations"]["readOnlyHint"], false);
    assert_eq!(tool(port, &token, "touch", json!({})).unwrap()["touched"], true);

    // A port that is taken says so and leaves the server switched on for when it is free.
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let status = server.set(None, None, Some(taken.local_addr().unwrap().port())).unwrap();
    assert!(status.enabled && !status.running && !status.error.is_empty(), "{status:?}");
    let _ = std::fs::remove_dir_all(dir);
}
