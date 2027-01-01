# Editing and getting changes out

## Changing values

On the page of an object, use the pen beside a value to edit it.

A reference is edited the same way: the pen points it at another object.

To set an attribute the object does not have yet, open "Defined by the standard but not set" on its page and set a value there.

A changed value is marked. Hover it to see the value in the file; right-click the row and choose "Revert to the File's Value" to take the change back.

## Changing objects

The menu of an object has:

- **New Object Like This**: an empty object of the same class.
- **Duplicate** and **Duplicate with Contents**: a copy, alone or with everything it contains.
- **Delete…**: CIMlens shows what else belongs to the object and asks whether to delete that too.

## Undo

Edit > Undo and Redo step through everything you changed, values and objects alike.

## Where your changes are

Changes are part of the [workspace](workspaces.md). They are **not written into the loaded files**. The toolbar shows that there are changes and leads to them.

Model > Review Changes… lists them all, and lets you:

- see the changed files in full, with the new values in place;
- see the difference models as they would be exported;
- put everything back to what the files say.

## Getting changes out

There are three ways, depending on what the receiver needs:

| Command | Writes | Use it when |
| --- | --- | --- |
| **File > Save Model As…** | the whole model with the changes, as new files | you want a complete, changed copy of the delivery |
| **Model > Export Changed Files…** | only the files that have changes, in full | the receiver replaces single files |
| **Model > Export Difference Models…** | one difference model (IEC 61970-552) per file that has changes | the receiver applies differences |

Files are written back **as they came in, except for what you changed**: a file without changes comes out byte for byte the same, and in a changed file only the changed values differ. Formatting, order and comments of the original are kept.

## Applying a difference model

Model > Apply Difference Model… makes the changes of a difference model (IEC 61970-552) on the loaded model. The result is one step that Undo takes back.

CIMlens tells you afterwards what did not go in cleanly: statements applied although the model did not have the value the difference replaces, and statements left out because they had no place in the model.
