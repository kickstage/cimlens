# Asking the model

The Query page (View > Query, Cmd/Ctrl+Shift+K) answers questions the lists cannot: "all lines above 100 km", "names used more than once", "objects per class".

## Two ways to write a query

- **Build it from parts**: choose a class, type a text, add conditions on attributes, choose the columns. This needs no query language.
- **Write SPARQL**. The code view goes on from what was built, so you can start with the builder and refine by hand.

A filter from the list can be carried over with "Refine Filter in Query…", so a search that got too complicated for the filter box continues here.

Run the query with Cmd/Ctrl+Enter. A long query can be stopped.

## What the model looks like to SPARQL

- Objects are named `urn:uuid:<mRID>`.
- Classes and attributes have the names of the standard, with the usual `cim:` prefix: `cim:ACLineSegment`, `cim:IdentifiedObject.name`.
- Values are typed from the schema, so numbers compare as numbers.
- The default graph is the whole model. Each loaded file is also a named graph, named by its model header, so `GRAPH ?g { … }` tells **which file says what**.

Examples, also offered on the page:

```sparql
# How many objects of each class
SELECT ?class (COUNT(*) AS ?objects)
WHERE { ?x a ?class }
GROUP BY ?class
ORDER BY DESC(?objects)
```

```sparql
# Names that are used more than once
SELECT ?name (COUNT(?x) AS ?times)
WHERE { ?x cim:IdentifiedObject.name ?name }
GROUP BY ?name
HAVING (COUNT(?x) > 1)
ORDER BY DESC(?times)
```

## The answer

Objects in the answer are links to their pages. Columns can be resized.

- **Save** keeps a query under a name. Saved queries are there for any model, not only the one on show.
- **Export** writes the rows to a CSV file or an Excel workbook. Objects are written with their mRID; the workbook carries the query on a second sheet, so the result says where it came from.
