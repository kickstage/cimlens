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

CIMlens can let an AI client on the same computer, such as Claude, read the model of the window in front: its objects, its problems and its schema. It does so as an MCP server.

- The server is **off** until you switch it on.
- It listens on this computer only.
- A client needs the **token** shown in the settings. The settings give the line to set up Claude Code and the configuration for other clients.
- By default clients can only read. A second switch lets them **change the model and the Studio, and write exports**. What a client changes is an edit like your own: it shows up under Review Changes and can be undone.

::: warning
The token lets a client in. Whoever has it and can reach this computer's own ports can read what you have open. Keep it to the clients you set up, and renew it if in doubt: clients with the old token are then no longer let in.
:::

## Updates

CIMlens looks for a newer version and tells you in the status bar when there is one. Looking sends the version in use and nothing about your models or your computer. A new version is downloaded only when you ask for it.
