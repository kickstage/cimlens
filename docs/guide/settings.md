# Plugins, AI clients and updates

All of this is under Settings… (Cmd/Ctrl+,).

## Plugins

Plugins add to CIMlens: places to open models from, exports, checks, commands, and sometimes pages or panels of their own.

- **Install from file…** reads a `.cimlensplugin` file and shows, before anything is installed, what the plugin brings and what it asks to reach.
- **The switch** turns a plugin on or off for the workspace in front. Other workspaces keep it as they have it.
- **Uninstall…** removes it from the computer.

A plugin runs sealed off: it sees the model it is given, and no files, no network and nothing else of your computer, unless it asked for it and the install dialog said so. The exception is a plugin that brings a user interface of its own: that part runs in the window and can do what the window can. CIMlens warns about it when installing. Install such a plugin only if you trust where it comes from.

Writing plugins is covered in the [plugin guide](../plugins/index.md).

## Standards

Schemas, your own schemas and rule sets: see [Checking a model](checking.md#which-schema-is-used).

## AI clients (MCP)

CIMlens can let an AI client on the same computer, such as Claude, work with the window in front. It does so as an MCP server.

- The server is **off** until you switch it on.
- It listens on this computer only.
- A client needs the **token** shown in the settings. The settings give the line to set up Claude Code and the configuration for other clients.

### What clients get

Without asking you, a client can:

- read the standards and your profiles,
- work in the Studio,
- hand you a query: it puts the SPARQL query into the Query page, you run it, and the result stays on your screen. The client is told only whether the query is well-formed.

None of this shows a client the model you have open.

### Your data: asked once per workspace

What a client reads goes to whoever runs the AI model behind it. So the first time a client wants to read or change the data of a workspace, CIMlens asks you in that window, and the client waits for your answer:

- **Allow for this workspace**: clients read the objects and values, run queries, rule sets and exports, and change the model.
- **Don't allow**: clients get nothing of this workspace's data. They are told so and can still hand you queries.

Your answer is kept with the [workspace](workspaces.md), so you are asked once per workspace and not again. For a model without a saved workspace it holds until the window is closed or another model is opened in it.

While the server runs, the status bar says how things stand for the model in front: clients can work with it, it is kept from them, or they will ask first. Click there to change your answer or to be asked again. You can also decide before any client asks.

What a client changes is an edit like your own: it shows up under Review Changes and can be undone.

::: warning
The token lets a client in. Whoever has it and can reach this computer's own ports can do what you allowed. Keep it to the clients you set up, and renew it if in doubt: clients with the old token are then no longer let in.

Your answer limits what CIMlens gives out. It cannot stop you from pasting data into a chat yourself.
:::

## Updates

CIMlens looks for a newer version and tells you in the status bar when there is one. Looking sends the version in use and nothing about your models or your computer. A new version is downloaded only when you ask for it.
