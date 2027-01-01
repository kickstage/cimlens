# The Studio

The window has two modes, switched in the toolbar:

- **Data** shows the loaded model.
- **Studio** shows the **schema** the model is read against: the classes, attributes and enumerations of the standard, and profiles of your own.

You can open the Studio without any data, from the welcome screen, to read a standard.

## Reading the standard

The Studio lists the classes of the standard. The page of a class shows what the standard says about it: its description, what it inherits from, its attributes and associations with datatype and multiplicity, and the profiles (EQ, SSH, TP and the others) it appears in.

From the data you get there with "Show Class in Studio" in an object's menu. Go > Go to Object… finds classes and attributes by name too.

## Projects: profiles of your own

Real models rarely stop at the standard. Vendors add attributes, projects add classes. Without a definition, CIMlens reports these as unknown in the Problems list.

A **project** in the Studio is where you define them:

- **a class** or **an enumeration**,
- **an attribute** or **an association** on a class of the standard or of the project,
- **a profile**: a kind of file of your own, beside EQ, SSH and the others of the standard. What you define in a profile is expected in its files only.

What a project defines is laid over the standard. Once a class or attribute is defined, it has a description and a datatype, it is checked, and it no longer counts as unknown.

### Starting from the model

You do not have to type definitions from nothing. Where the loaded model uses something no schema defines:

- right-click the attribute or class in Data and define it from there, or
- let the Studio define everything undefined in one go.

CIMlens proposes each definition from how the model uses it: the datatype from the values, the class from the name. Review the result afterwards.

### Checking as you go

While data is loaded, it is checked against the project as you write it. The project's page shows what the project comes to on the loaded model, so you see at once whether a definition fits the data.

### Where a project lives

A project belongs to the [workspace](workspaces.md) and is saved with it. Every ticked project of the workspace is part of the schema the workspace reads its data against.

To use a project elsewhere, export it with File > Export > Studio Project as RDFS and SHACL…. The RDFS can be added on another computer under Settings… > Standards; the SHACL can be run as a rule set by any tool that takes SHACL.
