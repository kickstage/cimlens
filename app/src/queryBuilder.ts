import type { Vocabulary } from "./queryComplete";

/** How a condition compares an attribute. */
export const OPS = [
  { id: "contains", label: "contains", value: true },
  { id: "is", label: "is", value: true },
  { id: "not", label: "is not", value: true },
  { id: "starts", label: "starts with", value: true },
  { id: "gt", label: ">", value: true },
  { id: "ge", label: "≥", value: true },
  { id: "lt", label: "<", value: true },
  { id: "le", label: "≤", value: true },
  { id: "set", label: "is set", value: false },
  { id: "unset", label: "is not set", value: false },
] as const;
export type Op = (typeof OPS)[number]["id"];

/** An attribute by its name in the vocabulary ("cim:ACLineSegment.r"). */
export type Cond = { prop: string; op: Op; value: string };

/**
 * A query put together from parts. It starts as what the list filter takes
 * (text, class, container) and grows by conditions and columns. It is turned
 * into SPARQL to be run, which is also what the code view goes on from.
 */
export type Build = {
  /** Local name of the class, or "" for any. */
  klass: string;
  /** As typed into the filter box: words for name, description or mRID, "quoted" for any value, :part for the class. */
  text: string;
  within: { iri: string; label: string } | null;
  conds: Cond[];
  columns: string[];
  /** "" for none, "name", or an attribute among the columns. */
  sort: string;
  descending: boolean;
  limit: string;
};

export const EMPTY: Build = { klass: "", text: "", within: null, conds: [], columns: [], sort: "name", descending: false, limit: "" };

/** The first line of a kept query that was built: the parts it was built from. */
const HEAD = "#cimlens-builder ";

export function withParts(b: Build, sparql: string): string {
  return `${HEAD}${JSON.stringify(b)}\n${sparql}`;
}

export function partsOf(text: string): Build | null {
  if (!text.startsWith(HEAD)) return null;
  try {
    const b = JSON.parse(text.slice(HEAD.length, text.indexOf("\n") < 0 ? undefined : text.indexOf("\n")));
    return { ...EMPTY, ...b, conds: Array.isArray(b.conds) ? b.conds : [], columns: Array.isArray(b.columns) ? b.columns : [] };
  } catch {
    return null;
  }
}

export const local = (name: string) => name.slice(name.indexOf(":") + 1);
const str = (text: string) => `"${text.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n").replace(/\r/g, "\\r")}"`;
const number = (text: string) => (text.trim() !== "" && Number.isFinite(Number(text.trim())) ? String(Number(text.trim())) : null);

/** The filter box's text taken apart the way the list filter does it. */
export function words(text: string): { names: string[]; anywhere: string[]; classParts: string[] } {
  const anywhere: string[] = [];
  let plain = "";
  text
    .replace(/[“”„«»]/g, '"')
    .split('"')
    .forEach((part, i) => {
      if (i % 2 === 1 && part) anywhere.push(part.toLowerCase());
      else if (i % 2 === 0) plain += `${part} `;
    });
  const names: string[] = [];
  const classParts: string[] = [];
  for (const t of plain.toLowerCase().split(/\s+/).filter(Boolean)) {
    if (t.startsWith(":")) {
      if (t.length > 1) classParts.push(t.slice(1));
      continue;
    }
    const bare = t.replace(/^(urn:uuid:|#_|_)/, "");
    if (bare) names.push(bare);
  }
  return { names, anywhere, classParts };
}

/** The attributes to offer: those the objects of the class set, or all the model uses. */
export function propsOf(v: Vocabulary, klass: string): string[] {
  const c = klass ? v.classes.find((k) => local(k.name) === klass) : null;
  const names = c ? c.props.map((i) => v.props[i].name) : v.props.map((p) => p.name);
  return names.sort((a, b) => local(a).localeCompare(local(b)));
}

/** The query as SPARQL, and what of it could not be said. */
export function compile(b: Build, v: Vocabulary): { text: string; problems: string[] } {
  const problems: string[] = [];
  const named = (ending: string) => v.props.find((p) => p.name.endsWith(ending))?.name;
  const nameProp = named(":IdentifiedObject.name");
  const descriptionProp = named(":IdentifiedObject.description");
  const shortNameProp = named(":IdentifiedObject.shortName");
  const klass = b.klass ? v.classes.find((k) => local(k.name) === b.klass) : null;
  if (b.klass && !klass) problems.push(`The model has no ${b.klass}.`);
  const { names, anywhere, classParts } = words(b.text);

  const taken = new Set(["object", "class", "name", "description", "shortName", "attribute", "value", "none"]);
  const vars = new Map<string, string>();
  if (nameProp) vars.set(nameProp, "name");
  if (descriptionProp) vars.set(descriptionProp, "description");
  if (shortNameProp) vars.set(shortNameProp, "shortName");
  const variable = (prop: string) => {
    let name = vars.get(prop);
    if (name) return `?${name}`;
    const base = (local(prop).split(".").at(-1) ?? "v").replace(/\W/g, "_").replace(/^(.)/, (c) => c.toLowerCase()) || "v";
    name = /^[a-z_]/i.test(base) ? base : `v${base}`;
    for (let n = 2; taken.has(name); n++) name = `${base}${n}`;
    taken.add(name);
    vars.set(prop, name);
    return `?${name}`;
  };

  const select = ["?object"];
  const where: string[] = [];
  /** Attributes a line of the pattern already asks for: they are not asked for again as optional. */
  const bound = new Set<string>();
  /** Those of them asked for as optional only. */
  const loose = new Set<string>();
  const optional = (prop: string) => {
    if (bound.has(prop)) return;
    bound.add(prop);
    loose.add(prop);
    where.push(`OPTIONAL { ?object ${prop} ${variable(prop)} }`);
  };

  if (klass) {
    where.push(`?object a ${klass.name} .`);
  } else {
    where.push("?object a ?class .");
    select.push("?class");
  }
  if (b.within) {
    if (v.containment.length > 0) where.push(`?object (${v.containment.join("|")})+ <${b.within.iri}> .`);
    else problems.push("The model says nothing about what lies in what.");
  }
  if (names.length > 0) {
    if (nameProp) optional(nameProp);
    if (descriptionProp) optional(descriptionProp);
    if (shortNameProp) optional(shortNameProp);
    const told = [nameProp && 'COALESCE(?name, "")', descriptionProp && 'COALESCE(?description, "")', shortNameProp && 'COALESCE(?shortName, "")', "STR(?object)"].filter(Boolean).join(', " ", ');
    const hay = `LCASE(${told.includes(",") ? `CONCAT(${told})` : told})`;
    where.push(`FILTER(${names.map((n) => `CONTAINS(${hay}, ${str(n)})`).join(" && ")})`);
  }
  if (!klass) for (const part of classParts) where.push(`FILTER(CONTAINS(LCASE(STRAFTER(STR(?class), "#")), ${str(part)}))`);
  for (const [i, text] of anywhere.entries()) {
    const n = i === 0 ? "" : String(i + 1);
    where.push(`FILTER EXISTS { ?object ?attribute${n} ?value${n} . FILTER(CONTAINS(LCASE(STR(?value${n})), ${str(text)})) }`);
  }

  for (const c of b.conds) {
    const prop = v.props.find((p) => p.name === c.prop);
    const op = OPS.find((o) => o.id === c.op);
    if (!prop || !op || (op.value && c.value.trim() === "")) continue;
    if (c.op === "unset") {
      where.push(`FILTER NOT EXISTS { ?object ${prop.name} ?none }`);
      continue;
    }
    const x = variable(prop.name);
    if (!bound.has(prop.name)) {
      bound.add(prop.name);
      where.push(`?object ${prop.name} ${x} .`);
    } else if (loose.delete(prop.name)) {
      where.push(`FILTER(BOUND(${x}))`);
    }
    if (c.op === "set") continue;
    const typed = c.value.trim();
    const n = number(typed);
    const compare = { gt: ">", ge: ">=", lt: "<", le: "<=" }[c.op as string];
    if (compare) {
      if (n == null) problems.push(`${local(prop.name)} ${op.label} needs a number.`);
      else where.push(`FILTER(xsd:double(${x}) ${compare} ${n})`);
      continue;
    }
    // What a reference points at is told by its name; an enumeration value by its own.
    let told = `LCASE(STR(${x}))`;
    if (prop.reference && nameProp) {
      where.push(`OPTIONAL { ${x} ${nameProp} ${x}Name }`);
      told = `LCASE(COALESCE(${x}Name, STR(${x})))`;
    }
    const lower = str(typed.toLowerCase());
    let test: string;
    if (c.op === "contains") test = `CONTAINS(${told}, ${lower})`;
    else if (c.op === "starts") test = `STRSTARTS(${told}, ${lower})`;
    else if (n != null && !prop.reference) test = `xsd:double(${x}) = ${n}`;
    else if (prop.reference) test = `(${told} = ${lower} || STRENDS(LCASE(STR(${x})), ${str(`.${typed.toLowerCase()}`)}))`;
    else test = `${told} = ${lower}`;
    where.push(c.op === "not" ? `FILTER(!(${test}))` : `FILTER(${test})`);
  }

  for (const name of b.columns) {
    if (!v.props.some((p) => p.name === name)) continue;
    const x = variable(name);
    if (!select.includes(x)) select.push(x);
    optional(name);
  }

  let order = "";
  if (b.sort === "name" && nameProp) {
    optional(nameProp);
    order = "LCASE(?name)";
  } else if (b.sort && b.sort !== "name" && b.columns.includes(b.sort) && vars.has(b.sort)) {
    order = variable(b.sort);
  }
  const limit = b.limit.trim() === "" ? null : Number(b.limit);
  if (limit != null && !(Number.isInteger(limit) && limit > 0)) problems.push("The limit needs a whole number.");

  const lines = [`SELECT ${select.join(" ")}`, "WHERE {", ...where.map((w) => `  ${w}`), "}"];
  if (order) lines.push(`ORDER BY ${b.descending ? `DESC(${order})` : order}`);
  if (limit != null && Number.isInteger(limit) && limit > 0) lines.push(`LIMIT ${limit}`);
  return { text: `${lines.join("\n")}\n`, problems };
}
