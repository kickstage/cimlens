# Comparing models

Model > Compare With… (Cmd/Ctrl+D) compares the loaded model with another one: a second delivery, last week's version, the same model from another tool.

Choose the other model's files, archive or folder. CIMlens tells the two apart object by object and shows:

- **objects both models have, with the attributes they disagree on**, value beside value;
- **objects the other model has and this one lacks**;
- **objects this model has and the other lacks**.

Every object in the result is a link to its page.

## From comparison to difference model

The comparison can be written out as a **difference model** (IEC 61970-552) that turns this model into the other. That is the file to hand on when the receiver works with differences.

The other direction is Model > Apply Difference Model…, described under [Editing](editing.md#applying-a-difference-model).

## Comparing with your own changes

To see what you changed since opening the files, you do not need Compare: Model > Review Changes… (Cmd/Ctrl+Shift+D) lists your edits. See [Editing](editing.md#where-your-changes-are).
