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

### What clients may do

What a client reads goes to whoever runs the model behind it. So you choose how much of your data it gets, and the default is none:

| Level | Clients can | They see of your model |
| --- | --- | --- |
| **Standards only** (default) | read the standards and your profiles, work in the Studio, and hand you queries to run | nothing |
| **Read the model** | also read objects and values, run queries, list problems and changes | everything |
| **Work on the model** | also change the model, run rule sets and plugins, and write exports | everything |

With "Standards only" you can still have a model write a query for you: the client puts the SPARQL query into the Query page, you run it, and the result stays on your screen. The client is told only whether the query is well-formed.

"Choose each permission by itself…" opens the single switches behind the levels. One of them is in between: **the model in outline** shows a client which classes the model has and how many objects, but no names, values, identifiers or file names. That helps it write queries that fit the model without seeing the data.

Tools a client has no permission for are not offered to it at all.

### Keeping one workspace to yourself

"Never show the data of this workspace to AI clients" is kept with the [workspace](workspaces.md) and is stronger than the level: for that workspace, clients get the standards, the Studio and handed-over queries, whatever is allowed otherwise. Use it for a delivery that must not leave the computer even when you let clients read other models.

While the server runs, the status bar says how much of the window in front clients get to see.

What a client changes is an edit like your own: it shows up under Review Changes and can be undone.

::: warning
The token lets a client in. Whoever has it and can reach this computer's own ports can do what you allowed. Keep it to the clients you set up, and renew it if in doubt: clients with the old token are then no longer let in.

The permissions limit what CIMlens gives out. They cannot stop you from pasting data into a chat yourself.
:::

## Updates

CIMlens looks for a newer version and tells you in the status bar when there is one. Looking sends the version in use and nothing about your models or your computer. A new version is downloaded only when you ask for it.
