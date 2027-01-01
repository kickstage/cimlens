# Getting started

CIMlens opens CGMES models (CIMXML, CGMES 2.4.15 and 3.0) and lets you look into them: browse and search the objects, edit them, check them, compare two models and ask them questions.

## Open a model

Choose File > Open Files…, or drop files on the window. You can open:

- single CIMXML files (`.xml`, `.rdf`),
- zip archives, including zips inside zips,
- whole folders.

Everything opened together is loaded as **one model**. That is how CGMES is meant: the equipment file, the steady state hypothesis, the topology, the boundary set and the others describe the same objects, and CIMlens shows each object once, with what every file says about it.

To bring more files into a model that is already open, for example a boundary set, use File > Add Files….

Plugins can add other places to open models from. They appear in the File menu as "Open from …".

## The window

| Part | What it is for |
| --- | --- |
| **Toolbar** | Back and forward, the switch between Data and Studio, and the pages that show the model as a whole (diagrams, map, query). |
| **List** on the left | The objects of the model, as Hierarchy, Classes or Models, with the filter box above. Problems has a list of its own. |
| **Page** on the right | What you picked: an object, a table of a class, a definition from the standard, a diagram. Pages open in tabs. |
| **Status bar** | How much is loaded, the schema in use, problems, dangling references, and changes that are waiting. Most of it can be clicked. |

The three lists show the same objects in different order:

- **Hierarchy**: regions, substations, voltage levels and what they contain.
- **Classes**: every class that has objects, with how many.
- **Models**: the model headers of the loaded files, so you can see which file brought what.

## What to read next

- [Workspaces and files](workspaces.md) explains what Save does and does not do. Read this one first: it is the idea that differs most from other tools.
- [Finding your way](browsing.md): filter, tabs, tables, diagrams and the map.
- [Editing and getting changes out](editing.md)
- [Checking a model](checking.md): problems, schemas and rule sets.
- [Comparing models](comparing.md)
- [Asking the model](query.md): the query builder and SPARQL.
- [The Studio](studio.md): reading the standard and writing profiles of your own.
- [Plugins, AI clients and updates](settings.md)
- [Keyboard shortcuts](shortcuts.md)
