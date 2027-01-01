# Your first plugin

This builds a plugin with one command: it lists the objects of the loaded model that have no name, as a table whose rows lead to the objects. At the end it is a file CIMlens installs.

## What you need

- A Rust toolchain from [rustup](https://rustup.rs), with the WebAssembly target:

  ```sh
  rustup target add wasm32-wasip2
  ```

  A Rust installed another way (Homebrew, a distribution's package) usually lacks that target.
- A checkout of CIMlens, for the tool that packs the plugin.

## The crate

```sh
cargo new --lib cimlens-unnamed
```

`Cargo.toml`:

```toml
[package]
name = "cimlens-unnamed"
version = "0.1.0"
edition = "2021"

[lib]
# `cdylib` is what a build for wasm32-wasip2 turns into the plugin; `rlib` is for tests and for compiling it in.
crate-type = ["cdylib", "rlib"]

[dependencies]
cimlens-plugin = { git = "https://github.com/kickstage/cimlens" }

# Built for WebAssembly, the plugin needs the side that talks to CIMlens.
[target.'cfg(target_family = "wasm")'.dependencies]
cimlens-plugin = { git = "https://github.com/kickstage/cimlens", features = ["guest"] }

# For the tests: a model to run the plugin on, the way CIMlens does.
[dev-dependencies]
cimlens = { git = "https://github.com/kickstage/cimlens" }
cimlens-cimxml = { git = "https://github.com/kickstage/cimlens", features = ["test-support"] }
```

With CIMlens checked out next to your crate, `path = "../cimlens/crates/cimlens-plugin"` (and `../cimlens`, `../cimlens/plugins/cimxml`) does the same without the network.

## The plugin

`src/lib.rs`:

```rust
use cimlens_plugin::{Command, Context, Host, Outcome, Param, Plugin, Table, Values};

const NAME: &str = "IdentifiedObject.name";

pub struct Unnamed;

// Built for wasm32-wasip2, this makes the crate a plugin CIMlens can install.
#[cfg(target_family = "wasm")]
cimlens_plugin::export_plugin!(Unnamed);

impl Plugin for Unnamed {
    fn id(&self) -> &str {
        "unnamed"
    }

    fn title(&self) -> &str {
        "Unnamed Objects"
    }

    fn register(&self, host: &mut Host) {
        host.command(List);
    }
}

/// The objects without a name, as a table whose rows lead to them.
struct List;

impl Command for List {
    fn id(&self) -> &str {
        "list"
    }

    fn title(&self) -> &str {
        "List Objects without a Name"
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::text("class", "Only class", "").optional()]
    }

    fn run(&self, cx: &Context, values: &Values) -> Result<Outcome, String> {
        let only = values.get("class").map(|c| c.trim()).filter(|c| !c.is_empty());
        let mut table = Table { columns: vec!["Class".into(), "Identifier".into()], ..Default::default() };
        // One pass over the model: every object with the first value of its name.
        for row in cx.model.scan(only, &[NAME]) {
            if row.values[0].as_deref().is_none_or(str::is_empty) {
                let class = row.class.rsplit(['#', '/']).next().unwrap_or(&row.class).to_string();
                table.rows.push(vec![class, row.id.clone()]);
                table.objects.push(Some(row.id));
            }
        }
        Ok(Outcome { message: Some(format!("{} objects have no name.", table.rows.len())), table: Some(table), ..Default::default() })
    }
}
```

What happens here:

- `Plugin::register` says what the plugin brings. The command's entry is known to CIMlens as `unnamed/list`: the plugin's id, then the entry's.
- `params` is what the user is asked before the command runs. CIMlens shows the form and hands over what was entered as `values`.
- `cx.model` is the loaded model. `scan` goes over it once and returns every object with the attributes asked for; that is much faster than a question per object.
- The `Outcome` carries a message and a table. `table.objects` names the object each row is about, so that a click on the row goes there.

## A test

The plugin runs natively as well, so it is tested like any Rust code. `Plugins` is what CIMlens itself keeps its plugins in:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use cimlens::plugin::{context, Plugins};
    use cimlens::view::Session;
    use cimlens_cimxml::fixtures::{store, EQ};

    #[test]
    fn lists_what_has_no_name() {
        let plugins = Plugins::new(Vec::new(), vec![Box::new(Unnamed)]);
        // A small model that comes with CIMlens for tests: a line with a name, a breaker without.
        let session = Session::new(store(&[("m_EQ.xml", EQ)]));
        let quiet = |_: &str| {};
        let cx = context(&session, None, &quiet);
        let out = plugins.command("unnamed/list", &cx, &Values::new()).unwrap();
        assert_eq!(out.table.unwrap().rows, [["FullModel", "m1"], ["Breaker", "b1"]]);
    }
}
```

```sh
cargo test
```

## The package

A plugin is handed around as one file. It is made from a folder with the built plugin and `plugin.json`, which says what the package is:

```json
{
  "id": "unnamed",
  "title": "Unnamed Objects",
  "version": "0.1.0",
  "author": "You",
  "description": "Lists the objects that have no name.",
  "backend": "plugin.wasm"
}
```

Build, lay out the folder, and pack it with `cimlens-pack` from the CIMlens checkout:

```sh
cargo build --lib --release --target wasm32-wasip2
mkdir -p package
cp target/wasm32-wasip2/release/cimlens_unnamed.wasm package/plugin.wasm
cp plugin.json package/
cargo run -q --manifest-path ../cimlens/Cargo.toml -p cimlens-wasm --bin cimlens-pack -- "$PWD/package" "$PWD/unnamed.cimlensplugin"
```

`cimlens-pack` loads the plugin the way installing does, so what it writes is known to load. It says what it found:

```text
Unnamed Objects 0.1.0 (323 kB): command "List Objects without a Name"
```

## Installing it

In CIMlens, open Settings… and its Plugins section, choose "Install from file…" and pick `unnamed.cimlensplugin`; opening the file with CIMlens leads to the same place. CIMlens shows what the plugin brings and what it asks to reach, and installs it on confirming. Open a model: the Model menu now has "List Objects without a Name".

Installing a plugin that is already installed replaces it with the one from the file.

## Next

- [What a plugin can bring](backend.md) covers data sources, exports, checks and commands that change the model.
- [A user interface of its own](interface.md) replaces the form with a dialog and adds sections to the page of an object.
- [Packaging, permissions and installing](packaging.md) has the manifest in full and what a plugin must ask for to reach a server.
