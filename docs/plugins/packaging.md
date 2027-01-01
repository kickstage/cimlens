# Packaging, permissions and installing

## The package

A plugin is handed around as one file, `name.cimlensplugin`. It is a zip with:

- `plugin.json`, which says what the package is;
- the plugin itself, a WebAssembly component, under the name `plugin.json` gives as `backend`;
- the files of its user interface, if it brings one.

## plugin.json

```json
{
  "id": "inventory",
  "title": "Inventory",
  "version": "1.2.0",
  "author": "Example Ltd",
  "description": "Opens models from the inventory service.",
  "website": "https://example.com/cimlens-inventory",
  "backend": "plugin.wasm",
  "ui": "ui/index.js",
  "capabilities": {
    "network": ["{host}:{port}"],
    "env": ["INVENTORY_URL"],
    "trust_roots": true
  }
}
```

| Field | Meaning |
| --- | --- |
| `id` | what tells the plugin apart: letters, digits, `-` and `_`, 64 at most. Required. |
| `title` | the name shown to the user. Required. |
| `version`, `author`, `description` | shown in the list of plugins |
| `website` | where to read more, as an `https` address; may be left out |
| `backend` | the file of the package that is the plugin. Required. |
| `ui` | the module of its user interface, if it brings one; it and what lies in its folder are served to the window |
| `capabilities` | what it asks to reach outside its sandbox; left out, it reaches nothing |

## Permissions

An installed plugin runs sealed off: it sees the model it is given, and no files, no network and nothing else of the computer. What it needs beyond that it asks for under `capabilities`, and the user is shown the list before installing.

| Capability | Grants |
| --- | --- |
| `network` | the servers it may connect to, as `host:port`. `*` stands for any host or any port. `{key}` stands for what the user entered for the parameter `key`, so a data source that asks for its server names it as `{host}:{port}`. |
| `env` | the environment variables it may read |
| `trust_roots` | the certificates the computer trusts, to check a server's against |

Ask for as little as the plugin needs. A plugin that names `{host}:{port}` can connect to the server the user entered and nowhere else; one that names `*:*` can connect anywhere, and the user is told so.

Also worth knowing:

- Every call gets a fresh instance. A plugin keeps nothing in memory between two runs.
- One run may take up to 3 GB of memory.
- A long run is ended when the user says stop.

## Building and packing

```sh
# The plugin, as a WebAssembly component.
cargo build --lib --release --target wasm32-wasip2

# The folder the package is made of.
mkdir -p package
cp target/wasm32-wasip2/release/my_plugin.wasm package/plugin.wasm
cp plugin.json package/

# The package. cimlens-pack is part of CIMlens; here it is checked out next to the plugin.
cargo run -q --manifest-path ../cimlens/Cargo.toml -p cimlens-wasm --bin cimlens-pack -- "$PWD/package" "$PWD/my-plugin.cimlensplugin"
```

`cimlens-pack <folder> <out.cimlensplugin>` takes `plugin.json` and the files beside it, laid out as in the package. It loads the plugin the way installing does and says what it brings, so a package that comes out is known to load.

The WebAssembly target comes with rustup: `rustup target add wasm32-wasip2`.

## Installing, switching and removing

Plugins are managed under Settings… > Plugins:

- **Install from file…** reads a `.cimlensplugin` file, shows what the plugin brings and what it asks to reach, and installs it on confirming. Opening such a file with CIMlens leads to the same place. A plugin that is already installed is replaced.
- **The switch** turns a plugin on or off for the workspace in front. It stays installed, and other workspaces keep it as they have it.
- **Uninstall…** deletes the plugin from the computer, for every workspace. It can be installed again from its file.

Installed plugins are kept in the application's own data folder, each in a folder of its own.
