# CIMlens

A desktop application for looking into CGMES models (CIMXML, CGMES 2.4.15 and 3.0): open a delivery, browse and search its objects, edit them, and write the files back as they came in but for what was changed.

Made by [Kickstage](https://kickstage.com).

## What it does

- Loads CIMXML files, folders and zips into an in-memory store and shows them by class, by containment and as tables.
- Edits values, references and objects with undo, and writes the changes as full files or as difference models (IEC 61970-552).
- Compares two models.
- Checks a model against its schema and against SHACL rule sets such as ENTSO-E's application profiles and QoCDC rules.
- Answers SPARQL queries from the loaded model.
- Shows the diagram layout and the geographical location a model brings along.
- Serves the model to AI clients on the same computer through an MCP server, off until switched on.
- Takes plugins: data sources, exports, checks, commands and views, built in or installed as WebAssembly components while the application runs.

## Building

Needed: a stable Rust toolchain, Node.js and pnpm, and what [Tauri 2](https://tauri.app/start/prerequisites/) needs on your platform.

```sh
pnpm --dir docs install   # once: what builds the documentation
cd app
pnpm install
pnpm help           # once, and after changing docs/: the help the application shows
pnpm tauri dev      # run from source
pnpm tauri build    # make the bundle; builds the help as well
```

Checks:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
cd app && pnpm build
```

The tests that build a plugin for WebAssembly need `rustup target add wasm32-wasip2`; without it they are skipped.

## Releasing

Set the version in `app/src-tauri/tauri.conf.json`, `app/src-tauri/Cargo.toml` and `app/package.json`, then push a tag `v<version>`. The [release workflow](.github/workflows/release.yml) builds the installers for macOS (Apple silicon and Intel), Windows and Linux and puts them into a draft release on GitHub, which is published by hand. Once it is published, the application finds it through `updates.cimlens.com` (served from [kickstage/cimlens-updates](https://github.com/kickstage/cimlens-updates)) and [cimlens.com](https://cimlens.com) offers its installers. Started by hand from the Actions page, the workflow only builds and keeps the installers with the run.

The installers are not signed with certificates of the operating systems yet, so macOS and Windows warn when they are first opened. The workflow's head says which secrets switch signing on.

## Documentation

The documentation is under [`docs/`](docs/index.md). It has a [guide to using CIMlens](docs/guide/index.md): workspaces and files, editing, checking, comparing, queries and the Studio. For developers it covers [writing plugins](docs/plugins/index.md): a first plugin from an empty crate, what a plugin can bring, a user interface of its own, and packaging.

The same pages are one site in two places: published at [docs.cimlens.com](https://docs.cimlens.com), and built into the application, where Help > CIMlens Help shows them without a connection. `pnpm --dir docs dev` serves the site while writing.

## Layout

| Path | What is there |
| --- | --- |
| `src/` | `cimlens`, the library: a loaded model with its schema, views, edits, workspaces and plugins |
| `crates/cimlens-model` | the in-memory object store |
| `crates/cimlens-diff` | difference models and comparison |
| `crates/cimlens-plugin` | what a plugin is written against |
| `crates/cimlens-wasm` | runs plugins that are installed while the application runs, and packs them (`cimlens-pack`) |
| `plugins/` | the plugins CIMlens comes with: CIMXML, differences, rules, query, diagrams, map, curves, regions, MCP |
| `app/` | the desktop application: React interface in `app/src`, Tauri backend in `app/src-tauri` |
| `docs/` | the documentation |
| `examples/plugin-demo` | an example plugin with one of each thing a plugin can bring; `pack.sh` makes its package |
| `schemas/` | ENTSO-E's RDFS files for CGMES 2.4.15 and 3.0 (Apache-2.0, see `schemas/NOTICE.txt`) |

Two examples measure loading and rule runs on a delivery of your own:

```sh
cargo run --release --example cimbench -- PATH...
cargo run --release -p cimlens-rules --example rulebench -- RULES_DIR PATH...
```

## Licence

MIT, see [LICENSE](LICENSE). The bundled schemas are ENTSO-E's, under Apache-2.0.
