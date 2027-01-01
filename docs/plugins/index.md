# Plugins

A plugin adds things to CIMlens without changing it. It can bring:

| What | Where the user finds it |
| --- | --- |
| A **data source**: a place models come from besides files, such as a database or a service | File, as "Open from …" |
| A **format**: a kind of file models are read from | the dialog for opening files |
| An **exporter**: a format the model, or something about it, goes out as | File > Export |
| A **check**: findings that join the problems list | the Model menu |
| A **command**: something to do with the loaded model, which can answer with a message, a table, an object to show, or changes to the model | a menu of its choice |
| A **user interface** of its own: dialogs, and sections on the page of an object | where its entries are |

A plugin is a Rust crate written against one small crate, [`cimlens-plugin`](https://github.com/kickstage/cimlens/tree/main/crates/cimlens-plugin). That crate has no part of CIMlens in it, so a plugin builds on its own and is easy to test.

## Two ways to ship one

The same code can reach CIMlens in two ways:

- **Installed while CIMlens runs.** The crate is built for WebAssembly (`wasm32-wasip2`) and packed into one file, `name.cimlensplugin`. The user installs it under Settings… > Plugins. This is the way for anything that is not part of CIMlens itself.
- **Compiled in.** A build of CIMlens starts with the plugin: `cimlens_app::run(context, vec![Box::new(MyPlugin)])`. The plugins CIMlens comes with (CIMXML, rules, query, diagrams, map and the others under [`plugins/`](https://github.com/kickstage/cimlens/tree/main/plugins)) are of this kind.

CIMlens does not tell the two apart once they are loaded.

## What a plugin sees

What passes between a plugin and CIMlens is plain data:

- It **reads the model** through the [`Model`](backend.md#reading-the-model) trait, in identifiers and text: objects, their attributes, who refers to them, a search.
- It **never holds the model**. A command that wants something changed says so as a difference (statements to add and the ones they replace); CIMlens makes the change as one step that Undo takes back.
- It is **told nothing about windows**. What it needs from the user it asks for as [parameters](backend.md#parameters), and CIMlens shows the form.

An installed plugin runs in a sandbox. It has no files, no environment and no network except what its package asks for and the user grants on installing; see [permissions](packaging.md#permissions). Every call gets a fresh instance, so a plugin keeps nothing between two runs.

## Where to go next

- [Your first plugin](first-plugin.md) builds a small one end to end.
- [`examples/plugin-demo`](https://github.com/kickstage/cimlens/tree/main/examples/plugin-demo) has one of each thing a plugin can bring, with a user interface in [`app/examples/demo.tsx`](https://github.com/kickstage/cimlens/blob/main/app/examples/demo.tsx).
