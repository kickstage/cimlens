# Checking a model

CIMlens checks a model in two layers. The first runs by itself on everything you open; the second you start when you want it.

## Schema checks: always on

As soon as a model is loaded, it is checked against the schema of its CIM version:

- what must be there and is missing,
- what is there and the standard does not know (a vendor extension, or a typo),
- values and references of the wrong shape,
- **dangling references**: references to objects that are in none of the loaded files.

The findings are in the Problems list (View > Problems). The status bar shows how many there are; click the number to list them.

The Problems list follows the filter, and can be shown as a table with a finding per row, to sort and export as CSV.

::: tip Dangling references are often not errors
A model that points into a boundary set you did not open has dangling references by design. Add the boundary set with File > Add Files… and they go away.
:::

## Which schema is used

A model gets the schemas of its CIM version: CGMES 2.4.15 and 3.0 come with CIMlens. The status bar names the schema in use; click it to choose another.

Settings… > Standards manages what is there:

- **Schemas** of the standard. Tick the ones to use for the models they fit.
- **Your own schemas**: profiles made in the [Studio](studio.md) and RDFS files added from disk, for example a vendor extension. They are laid over the standard schema they extend, so that what they define no longer counts as unknown.
- **Rule sets**, see below.

More packages can be downloaded there. Downloads come from ENTSO-E's library on GitHub; nothing about your model is sent.

## Rule sets: on demand

Rule sets go beyond the schema: they are SHACL constraints such as ENTSO-E's quality rules (QoCDC). Run them with Model > Run Rules… (Cmd/Ctrl+R):

1. Choose the rule sets and files to run.
2. Start the run. A dialog shows its progress: the rule file at work and, for a rule with many objects, how many of them are checked. Hide it to keep working; the status bar then has a line about the run, with Details to bring the dialog back. The run can be stopped at any time; the findings of the rule files that are finished are kept.
3. When the run ends, its findings join the Problems list, and the dialog says what the run came to. A rule file that could not be run is listed there with the full error, which can be copied.

Good to know:

- Rules of a profile only look at that profile's files; those of equipment and topology see the boundary files too. Rule files that compare profiles (their names say CrossProfile, AllProfiles, SolvedMAS or NotSolvedMAS) look at the whole model.
- Where a rule asks for an object of a class, such as a Switch, an object of a subclass, such as a Breaker, is accepted. The schema says which classes those are.
- **SPARQL rules are the slow kind.** On a large model a single file can take minutes and several GB of memory. The dialog marks them, and lets you pick only the quick ones.
- You can keep working while a run is going.

Plugins can bring checks of their own; they appear in the Model menu.
