# CIMlens documentation

CIMlens is a desktop application for looking into CGMES models: open a delivery, browse and search its objects, edit them, check them against schema and rule sets, and write the files back.

## Using CIMlens

- [Getting started](guide/index.md): opening a model and the parts of the window
- [Workspaces and files](guide/workspaces.md): what Save does, and why your files are never written over
- [Finding your way](guide/browsing.md): the filter, tabs, tables, diagrams and the map
- [Editing and getting changes out](guide/editing.md): changing values and objects, changed files and difference models
- [Checking a model](guide/checking.md): problems, schemas and rule sets
- [Comparing models](guide/comparing.md)
- [Asking the model](guide/query.md): the query builder and SPARQL
- [The Studio](guide/studio.md): reading the standard and writing profiles of your own
- [Plugins, AI clients and updates](guide/settings.md)
- [Keyboard shortcuts](guide/shortcuts.md)

## For developers

- [Plugins](plugins/index.md): what a plugin is and what it can add to CIMlens
  - [Your first plugin](plugins/first-plugin.md): from an empty crate to an installed plugin
  - [What a plugin can bring](plugins/backend.md): data sources, formats, exports, checks and commands
  - [A user interface of its own](plugins/interface.md): dialogs and sections on the page of an object
  - [Packaging, permissions and installing](plugins/packaging.md): the `.cimlensplugin` file and what a plugin may reach
- [Building CIMlens itself](https://github.com/kickstage/cimlens#building)
