#!/bin/sh
# Makes target/demo.cimlensplugin of the example plugin: its backend as a WebAssembly component, its user
# interface as a module, and plugin.json. Needs the wasm32-wasip2 target (rustup target add wasm32-wasip2).
set -eu
cd "$(dirname "$0")/../.."
out=target/plugin-demo
rm -rf "$out" && mkdir -p "$out"
cargo build -p cimlens-plugin-demo --lib --release --target wasm32-wasip2 --target-dir target/wasm
cp target/wasm/wasm32-wasip2/release/cimlens_plugin_demo.wasm "$out/plugin.wasm"
pnpm --dir app exec vite build --config examples/vite.config.ts
cp examples/plugin-demo/plugin.json "$out/"
cargo run -q -p cimlens-wasm --bin cimlens-pack -- "$out" target/demo.cimlensplugin
