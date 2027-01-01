# Workspaces and files

This is the idea to understand before anything else: **CIMlens never writes into the files you opened.** What you do is kept in a workspace, and the model goes out as new files only when you ask for that.

## What a workspace is

A workspace is what you are working on, kept in one small file (`.cimlens`). It holds:

- **where the data comes from**: the files, archives and folders you opened, or a data source and what you entered for it (passwords are never kept);
- **the changes** you made to the data;
- **the profiles** you wrote in the Studio;
- **which plugins** it runs with;
- **how you left the window**: the tabs, the list, the page on show.

The data itself is not in it. When a workspace is opened, CIMlens reads the files again and makes your changes on them again.

Every window is one workspace. File > New Workspace opens another window.

## What Save does

| Command | What it writes |
| --- | --- |
| **Save Workspace** | The workspace file, and nothing else. The loaded files stay exactly as they are. |
| **Save Workspace As…** | The same, under another name or in another place. |
| **Duplicate Workspace** | A copy in a new window, to try something without touching the first. |
| **Save Model As…** | The model with your changes, as new CIMXML files. The loaded files are not written over. |

So saving a workspace is always safe: it cannot damage a delivery. To hand the changed model to someone else, see [getting changes out](editing.md#getting-changes-out).

## Nothing is lost when you quit

While a workspace has something its file does not, CIMlens keeps a draft of it in its own folder. Quitting, or a crash, loses nothing.

- A workspace that was **never saved** comes back as it was with the next start. You are not asked about it when quitting.
- A workspace that **has a file** and unsaved changes asks whether to save when you close its window or quit.

## When the files have moved or changed

A workspace remembers each file by its full path and by its path from the workspace file's own folder. Moving the workspace together with its data, or the workspace alone, therefore still finds the files. Where a file is not found, CIMlens asks you to point to it.

When the data has changed since you made your edits, opening the workspace tells you what no longer fits:

- **A change was made although the data had another value** than when you first made it. Your change is in; check that it is still what you want.
- **A change has no place in the data any more**, because its file is not loaded or its object is gone. Such changes are kept with the workspace and shown in the status bar, so they can go in again once the data is back.

## Plugins belong to the workspace too

Which of the installed plugins run is kept per workspace. A workspace opened on a computer that lacks one of its plugins says so and opens without it.
