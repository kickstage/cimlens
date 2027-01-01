import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";

export type VClass = { name: string; count: number; doc: string; props: number[] };
export type VProp = { name: string; doc: string; reference: boolean; range: string };
export type Vocabulary = { prefixes: [string, string][]; classes: VClass[]; props: VProp[]; containment: string[] };

const KEYWORDS = ["SELECT", "DISTINCT", "WHERE", "OPTIONAL", "FILTER", "FILTER NOT EXISTS", "UNION", "MINUS", "BIND", "VALUES", "GRAPH", "GROUP BY", "ORDER BY", "DESC", "HAVING", "LIMIT", "OFFSET", "ASK", "CONSTRUCT", "DESCRIBE", "AS"];
const FUNCTIONS = ["COUNT", "SUM", "AVG", "MIN", "MAX", "SAMPLE", "GROUP_CONCAT", "STR", "LCASE", "UCASE", "CONTAINS", "STRSTARTS", "STRENDS", "REGEX", "REPLACE", "CONCAT", "STRLEN", "SUBSTR", "BOUND", "COALESCE", "IF", "ABS", "ROUND", "isIRI", "isLiteral", "xsd:double", "xsd:integer"];

/** Where in a statement the cursor is, as far as the text before it tells. */
export function place(before: string): { role: "subject" | "predicate" | "object" | "other"; subject?: string; predicate?: string } {
  const clean = before
    .replace(/<[^<>\s]*>/g, "<i>")
    .replace(/"(?:[^"\\\n]|\\.)*"/g, '"s"')
    .replace(/#[^\n]*/g, " ");
  const group = clean.slice(Math.max(clean.lastIndexOf("{"), clean.lastIndexOf("}")) + 1);
  if (!clean.includes("{")) return { role: "other" };
  let open = 0;
  for (const c of group) open += c === "(" ? 1 : c === ")" ? -1 : 0;
  if (open > 0) return { role: "other" };
  const statement = group
    .replace(/\b(FILTER|BIND|VALUES|OPTIONAL|GRAPH\s+\S+|MINUS|UNION)\b/gi, " ")
    .replace(/\([^()]*\)/g, " ")
    .split(/\.(?=\s|$)/)
    .at(-1)!;
  const parts = statement.split(";");
  const words = (s: string) => s.split(/[\s,]+/).filter(Boolean);
  const last = words(parts.at(-1)!);
  const listing = /,\s*$/.test(statement);
  if (parts.length > 1) {
    const subject = words(parts[0])[0];
    if (last.length === 0) return { role: "predicate", subject };
    if (last.length === 1 || listing) return { role: "object", subject, predicate: last[0] };
    return { role: "other" };
  }
  if (last.length === 0) return { role: "subject" };
  if (last.length === 1) return { role: "predicate", subject: last[0] };
  if (last.length === 2 || listing) return { role: "object", subject: last[0], predicate: last[1] };
  return { role: "other" };
}

const lowerFirst = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);

/** Completion from the model's own words: its classes after `a`, and after a subject the attributes its class sets. */
export function complete(vocabulary: () => Vocabulary | null) {
  return (context: CompletionContext): CompletionResult | null => {
    const word = context.matchBefore(/[?$]?[\w.:-]*/);
    const from = word ? word.from : context.pos;
    const typed = word ? word.text : "";
    const doc = context.state.doc.toString();
    const at = place(doc.slice(0, from));
    const variables = [...new Set(doc.match(/[?$][A-Za-z_]\w*/g) ?? [])].filter((v) => v !== typed);
    const variable = (v: string, boost = 0): Completion => ({ label: v, type: "variable", boost });
    const v = vocabulary();
    let options: Completion[] = [];
    if (typed.startsWith("?") || typed.startsWith("$")) {
      options = variables.map((name) => variable(name));
    } else if (at.role === "predicate" && v) {
      // The classes the query says the subject has; their attributes come first.
      const own = new Set<number>();
      if (at.subject && /^[?$]/.test(at.subject)) {
        const pattern = new RegExp(`\\${at.subject}\\s+(?:a|rdf:type)\\s+([A-Za-z_][\\w-]*:[\\w.-]*\\w)`, "g");
        for (const m of doc.matchAll(pattern)) v.classes.find((c) => c.name === m[1])?.props.forEach((p) => own.add(p));
      }
      options = v.props.map((p, i) => ({
        label: p.name,
        type: "property",
        detail: p.range || (p.reference ? "reference" : ""),
        info: p.doc || undefined,
        boost: own.has(i) ? 50 : 0,
      }));
      options.push({ label: "a", type: "keyword", detail: "rdf:type", boost: own.size > 0 ? 0 : 60 });
    } else if (at.role === "object" && v && (at.predicate === "a" || at.predicate === "rdf:type")) {
      options = v.classes.map((c) => ({ label: c.name, type: "class", detail: c.count.toLocaleString(), info: c.doc || undefined }));
    } else if (at.role === "object") {
      // A name for what the attribute gives: ?name after IdentifiedObject.name.
      const local = at.predicate?.split(/[.:]/).at(-1);
      const fresh = local && /^\w+$/.test(local) ? `?${lowerFirst(local)}` : null;
      options = variables.map((name) => variable(name));
      if (fresh && !variables.includes(fresh)) options.unshift(variable(fresh, 10));
      if (!context.explicit && typed === "") return options.length > 0 ? { from, options, validFor: /^[?$]?[\w.:-]*$/ } : null;
    } else {
      if (!context.explicit && typed === "") return null;
      options = [...variables.map((name) => variable(name, 5)), ...KEYWORDS.map((k) => ({ label: k, type: "keyword" })), ...FUNCTIONS.map((f) => ({ label: f, type: "function", apply: f.includes(":") ? f : `${f}(` }))];
      if (v) options.push(...v.prefixes.map(([p]) => ({ label: `${p}:`, type: "namespace" })));
    }
    if (options.length === 0) return null;
    return { from, options, validFor: /^[?$]?[\w.:-]*$/ };
  };
}
