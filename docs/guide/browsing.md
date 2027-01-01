# Finding your way

## The filter

Type in the box above the list to filter it (Cmd/Ctrl+F puts the cursor there; Escape takes the filter off).

- Several words narrow the match.
- By default the text is looked for in names. Put it in `"double quotes"` to look in **every value and reference**, for example an mRID or a number.
- A filter lists what matches in the **whole model**, whichever of Hierarchy, Classes and Models is on show.

Beside the box you can narrow further: to one class, to the profiles (EQ, SSH, TP and the others) an object appears in, and to the contents of one object ("Filter to Contents" in an object's menu).

When the filter is not enough, "Refine Filter in Query…" carries it over into the [query builder](query.md), where you can add conditions on attributes and choose columns.

## Go to an object

Go > Go to Object… (Cmd/Ctrl+P) finds an object, a class or an attribute by name or mRID from anywhere.

## The page of an object

Picking an object shows its page:

- **its values**, each with the attribute's datatype and unit;
- **what it points at**, as links;
- **what points at it**, grouped by attribute;
- **what the standard defines but the object does not set**, folded away until you open it;
- **problems** found about it.

The button at the top of the page, or a right-click on the object anywhere, opens everything that can be done with it: show it in the hierarchy or as XML, list its class, copy its name or mRID, duplicate or delete it. "Show Class in Studio" leads to what the standard says about its class.

**Show as XML** shows the object as the files write it: its element from each file that has one.

## Tabs and history

Pages open in tabs, like in a browser.

- A click with Cmd (Ctrl on Windows and Linux) held opens what it leads to in a **new tab**.
- Back and Forward step through the history of the tab. Backspace goes back as well.
- Double-click a tab to give it a name of your own; drag it to reorder.

## A class as a table

In Classes, a click on a class shows **all its objects as a table**: an object a row, an attribute a column. Sort by any column, and export it with File > Export > Table as CSV…. The whole model goes out as CSV files or an Excel workbook from the same menu.

## Diagrams and the map

If the model brings diagram layout (the DL profile), View > Diagrams shows its diagrams. If it brings geographical locations (GL), View > Map shows stations and lines on a map.

From an object, Go > Show in Diagram and Go > Show on Map lead to where it is drawn. Both are offered only where the model has something to show.
