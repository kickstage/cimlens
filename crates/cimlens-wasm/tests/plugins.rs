//! Plugins built for wasm32-wasip2 and loaded: the example plugin, which is the same code that is compiled
//! in elsewhere, and a fixture that builds models and misbehaves.
//!
//! The tests build the plugins themselves and need a Rust toolchain with the `wasm32-wasip2` target for it
//! (`rustup target add wasm32-wasip2`). Without one they say so and pass; with `CIMLENS_REQUIRE_WASM` set
//! they fail instead.

use cimlens::plugin::{context, settle, Plugins};
use cimlens::source::Values;
use cimlens::store::Store;
use cimlens::view::Session;
use cimlens_cimxml::fixtures::{store, EQ};
use cimlens_plugin::{File, Plugin};
use cimlens_wasm::{Grants, Library, Manifest, Package, Runtime, WasmPlugin};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Build the plugin crate at `manifest` for wasm32-wasip2 and give its component.
fn build(manifest: &Path, file: &str) -> Option<Vec<u8>> {
    let out = root().join("target/wasm");
    let mut cargo = Command::new("cargo");
    // A rustup toolchain has the target where the system's Rust may not.
    if let Some(home) = std::env::var_os("HOME") {
        let toolchains = Path::new(&home).join(".rustup/toolchains");
        if let Some(bin) = std::fs::read_dir(toolchains).ok().and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path().join("bin")).filter(|b| b.join("cargo").exists()))) {
            cargo = Command::new(bin.join("cargo"));
            cargo.env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        }
    }
    let done = cargo
        .args(["build", "--release", "--lib", "--target", "wasm32-wasip2", "--manifest-path"])
        .arg(manifest)
        .arg("--target-dir")
        .arg(&out)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTC")
        .output()
        .ok()?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(std::env::var_os("CIMLENS_REQUIRE_WASM").is_none(), "the plugin could not be built:\n{said}");
        eprintln!("skipped: no plugin could be built for wasm32-wasip2\n{}", said.lines().rev().take(4).collect::<Vec<_>>().join("\n"));
        return None;
    }
    std::fs::read(out.join("wasm32-wasip2/release").join(file)).ok()
}

fn demo() -> Option<&'static [u8]> {
    static WASM: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    WASM.get_or_init(|| build(&root().join("examples/plugin-demo/Cargo.toml"), "cimlens_plugin_demo.wasm")).as_deref()
}

fn fixture() -> Option<&'static [u8]> {
    static WASM: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    WASM.get_or_init(|| build(&root().join("crates/cimlens-wasm/tests/fixture/Cargo.toml"), "cimlens_wasm_fixture.wasm")).as_deref()
}

fn values(pairs: &[(&str, &str)]) -> Values {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn one(plugin: WasmPlugin) -> Plugins {
    Plugins::new(Vec::new(), vec![Box::new(plugin)])
}

#[test]
fn the_example_plugin_runs_loaded_as_it_does_compiled_in() {
    let Some(wasm) = demo() else { return };
    let plugin = Runtime::new().unwrap().load(wasm, Grants::default()).unwrap();
    assert_eq!((plugin.id(), plugin.title()), ("demo", "Demo"));
    let plugins = one(plugin);
    let entries = plugins.entries();
    assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["demo/object-list", "demo/same-name", "demo/rename", "demo/census"]);
    assert_eq!(entries[0].params.len(), 2);

    let twin = EQ.replace("</rdf:RDF>", "<cim:ACLineSegment rdf:ID=\"_l2\"><cim:IdentifiedObject.name>A &amp; B</cim:IdentifiedObject.name></cim:ACLineSegment></rdf:RDF>");
    let mut session = Session::new(store(&[("m_EQ.xml", &twin)]));
    let said = std::sync::Mutex::new(Vec::new());
    let progress = |step: &str| said.lock().unwrap().push(step.to_string());
    let cx = context(&session, Some("l1".into()), &progress);

    let files = plugins.export("demo/object-list", &cx, &values(&[("class", "ACLineSegment"), ("separator", ",")])).unwrap();
    assert_eq!(String::from_utf8_lossy(&files[0].data), "id,class,name\n\"l1\",ACLineSegment,\"A & B\"\n\"l2\",ACLineSegment,\"A & B\"\n");
    assert_eq!(said.lock().unwrap().as_slice(), ["Writing the list"]);

    let found = plugins.check("demo/same-name", &cx, &Values::new()).unwrap();
    assert_eq!(found.iter().map(|f| f.focus.as_str()).collect::<Vec<_>>(), ["urn:uuid:l1", "urn:uuid:l2"]);
    assert_eq!(plugins.call("demo", &cx, "referrers", Value::Null).unwrap()["count"], 1);
    assert!(plugins.call("demo", &cx, "none", Value::Null).unwrap_err().contains("no method"));
    assert_eq!(plugins.command("demo/census", &cx, &Values::new()).unwrap().table.unwrap().rows[0], ["ACLineSegment", "2"]);

    // What a command wants changed is changed here, as a step that can be taken back.
    let renamed = plugins.command("demo/rename", &cx, &values(&[("name", "North line")])).unwrap();
    let done = settle(&mut session, renamed).unwrap();
    assert_eq!((done.changes.unwrap().applied, done.reveal), (1, session.store.lookup(b"l1")));
    assert_eq!(session.store.literal(session.store.lookup(b"l1").unwrap(), "IdentifiedObject.name").as_deref(), Some("North line"));
}

#[test]
fn a_loaded_plugin_brings_models_and_formats() {
    let Some(wasm) = fixture() else { return };
    let plugins = one(Runtime::new().unwrap().load(wasm, Grants::default()).unwrap());

    // A data source hands over graphs it put together; they become a model like any other.
    let sources = plugins.sources();
    assert_eq!(sources.list().iter().map(|s| (s.id.as_str(), s.params.len())).collect::<Vec<_>>(), [("made", 2)]);
    let loaded = sources.load("made", &values(&[("name", "first")]), &|_| {}).unwrap();
    assert_eq!((loaded.title.as_str(), loaded.notes.as_slice()), ("made for first", ["two lines".to_string()].as_slice()));
    let (st, _) = Store::build_from(loaded.graphs.into_iter().map(cimlens_cimxml::input::part).collect()).unwrap();
    assert_eq!((st.resource_count(), st.literal(st.lookup(b"m1").unwrap(), "IdentifiedObject.name").as_deref()), (2, Some("first")));
    assert_eq!(sources.load("made", &values(&[("name", "nothing")]), &|_| {}).err().unwrap(), "there is nothing by that name");
    // Secrets are not for keeping, whoever asks for them.
    assert_eq!(sources.storable("made", &values(&[("name", "x"), ("password", "y")])), values(&[("name", "x")]));

    // A format reads files by what they end in.
    let format = plugins.format_for("LINES").unwrap();
    let parts = format.read(vec![File::text("a.lines", "x1;One\nx2;Two\n")], &|_| {}).unwrap();
    let (st, _) = Store::build_from(parts.into_iter().map(cimlens_cimxml::input::part).collect()).unwrap();
    assert_eq!((st.resource_count(), st.graph_name(0)), (2, "a.lines_EQ.xml"));
    assert!(plugins.format_for("xml").is_none());
}

#[test]
fn what_a_plugin_does_wrong_stays_its_own() {
    let Some(wasm) = fixture() else { return };
    let runtime = Runtime::new().unwrap();
    let plugins = one(runtime.load(wasm, Grants::default()).unwrap());
    let session = Session::new(store(&[("m_EQ.xml", EQ)]));
    let quiet = |_: &str| {};

    // A panic ends that run and nothing else; the next one starts afresh.
    let cx = context(&session, None, &quiet);
    assert!(plugins.command("fixture/panic", &cx, &Values::new()).unwrap_err().starts_with("Fixture failed unexpectedly"));
    assert_eq!(plugins.call("fixture", &cx, "env", json!("HOME")).unwrap(), Value::Null);

    // One that never comes back is ended when the user says stop.
    let stop = AtomicBool::new(false);
    let cancelled = || stop.load(Ordering::Relaxed);
    let cx = context(&session, None, &quiet).stoppable(&cancelled);
    let clock = std::time::Instant::now();
    let ended = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            stop.store(true, Ordering::Relaxed);
        });
        plugins.command("fixture/spin", &cx, &Values::new())
    });
    assert_eq!(ended.unwrap_err(), "Fixture was stopped");
    assert!(clock.elapsed() < std::time::Duration::from_secs(10));

    // What is not a plugin is not loaded.
    assert!(runtime.load(b"not wasm", Grants::default()).is_err());
}

#[test]
fn a_plugin_reaches_only_what_it_was_granted() {
    let Some(wasm) = fixture() else { return };
    let runtime = Runtime::new().unwrap();
    let session = Session::new(store(&[("m_EQ.xml", EQ)]));
    let quiet = |_: &str| {};
    let cx = context(&session, None, &quiet);
    // Something to connect to, on this machine.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let here = listener.local_addr().unwrap().to_string();
    std::env::set_var("CIMLENS_TEST_GRANTED", "yes");

    // Granted nothing, it has no network, no environment, no certificates and no files.
    let bare = one(runtime.load(wasm, Grants::default()).unwrap());
    assert!(bare.call("fixture", &cx, "connect", json!(here)).unwrap().get("Err").is_some());
    assert_eq!(bare.call("fixture", &cx, "env", json!("CIMLENS_TEST_GRANTED")).unwrap(), Value::Null);
    assert_eq!(bare.call("fixture", &cx, "roots", Value::Null).unwrap(), 0);
    assert!(bare.call("fixture", &cx, "files", Value::Null).unwrap().get("Err").is_some());

    // Granted one server and one variable, it has those and no others.
    let grants = Grants { network: vec![here.clone()], env: vec!["CIMLENS_TEST_GRANTED".into()], trust_roots: false };
    let some = one(runtime.load(wasm, grants).unwrap());
    assert_eq!(some.call("fixture", &cx, "connect", json!(here)).unwrap(), json!({ "Ok": "connected" }));
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    assert!(some.call("fixture", &cx, "connect", json!(other.local_addr().unwrap().to_string())).unwrap().get("Err").is_some());
    assert_eq!(some.call("fixture", &cx, "env", json!("CIMLENS_TEST_GRANTED")).unwrap(), "yes");
    assert_eq!(some.call("fixture", &cx, "env", json!("HOME")).unwrap(), Value::Null);
}

#[test]
fn a_package_is_installed_switched_off_and_removed() {
    let Some(wasm) = fixture() else { return };
    let dir = std::env::temp_dir().join(format!("cimlens-plugins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let library = || Library::open(Some(dir.clone()), Runtime::new().unwrap());
    let manifest = |version: &str| Manifest {
        id: "fixture".into(),
        title: "Fixture".into(),
        version: version.into(),
        backend: "plugin.wasm".into(),
        ui: Some("ui/index.js".into()),
        capabilities: Grants { network: vec!["{host}:5432".into()], ..Grants::default() },
        ..Manifest::default()
    };
    let files = || vec![("plugin.wasm".to_string(), wasm.to_vec()), ("ui/index.js".to_string(), b"export default {}".to_vec()), ("ui/more/part.js".to_string(), b"1".to_vec())];
    let package = Package::new(manifest("1.0"), files()).unwrap().pack();

    // Looked at, nothing is kept; what it brings and asks for is known.
    let lib = library();
    let seen = lib.inspect(&package).unwrap();
    assert_eq!((seen.brings.len(), seen.ui, seen.asks.network.len(), seen.replaces, lib.list().len()), (4, true, 1, None, 0));
    // A package whose plugin says it is another is not what it says.
    let other = Package::new(Manifest { id: "other".into(), ..manifest("1.0") }, files()).unwrap().pack();
    assert!(lib.inspect(&other).unwrap_err().contains("says"));
    assert!(lib.install(b"junk").is_err() && lib.list().is_empty());

    // Installed, it is on, runs with what it asked for, and is still there after a restart.
    assert!(lib.install(&package).unwrap().enabled);
    let lib = library();
    assert_eq!(lib.list().iter().map(|i| (i.id.as_str(), i.version.as_str(), i.enabled, i.brings.len())).collect::<Vec<_>>(), [("fixture", "1.0", true, 4)]);
    let plugin = lib.load("fixture").unwrap();
    assert_eq!((plugin.id(), plugin.grants().network.len()), ("fixture", 1));
    // Loading it again takes what was made of it the first time.
    assert!(std::fs::read_dir(dir.join("fixture")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".cwasm")));
    assert_eq!(lib.load("fixture").unwrap().id(), "fixture");

    // Its user interface is served from its folder and from nowhere else.
    assert_eq!(lib.ui("fixture").unwrap().0, "ui/index.js");
    assert_eq!(lib.ui_file("fixture", "ui/more/part.js").as_deref(), Some(b"1".as_slice()));
    for path in ["plugin.wasm", "plugin.json", "ui/../plugin.json", "../state.json", "/etc/hosts", "ui/none.js"] {
        assert!(lib.ui_file("fixture", path).is_none(), "{path}");
    }

    // The same plugin again is an update.
    let newer = Package::new(manifest("1.1"), files()).unwrap().pack();
    assert_eq!(lib.inspect(&newer).unwrap().replaces.as_deref(), Some("1.0"));
    lib.install(&newer).unwrap();
    assert_eq!(lib.list()[0].version, "1.1");

    // Switched off it stays, serves nothing, and is not among those to run; removed it is gone.
    lib.enable("fixture", false).unwrap();
    assert!(lib.enabled().is_empty() && lib.ui_file("fixture", "ui/index.js").is_none() && !library().list()[0].enabled);
    lib.remove("fixture").unwrap();
    assert!(lib.list().is_empty() && !dir.join("fixture").exists() && lib.remove("fixture").is_err() && lib.load("fixture").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
