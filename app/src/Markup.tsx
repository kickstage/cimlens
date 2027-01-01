import { useLayoutEffect, useRef } from "react";

/*
 * The descriptions of a standard carry a little HTML: <i>Pfrac</i>, lists, a character written as
 * an entity. They are shown as what they mean. Only the tags named here are taken as markup and
 * the nodes are built one by one, so nothing a schema file says can become more than text.
 */
const KEEP = new Set(["i", "b", "em", "strong", "u", "sub", "sup", "code", "ul", "ol", "li", "p", "br"]);
/** Tags that only say how to paint: they go, what they hold stays. */
const DROP = new Set(["font", "span", "div"]);
const TAG = /<(\/?)([a-zA-Z][a-zA-Z0-9]*)(?:\s[^<>]*)?\/?>/g;
const NAMED: Record<string, string> = { lt: "<", gt: ">", amp: "&", quot: '"', apos: "'", nbsp: " " };

function decode(text: string): string {
  return text.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/g, (all, name: string) => {
    if (name[0] !== "#") return NAMED[name.toLowerCase()] ?? all;
    const code = name[1] === "x" || name[1] === "X" ? parseInt(name.slice(2), 16) : parseInt(name.slice(1), 10);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : all;
  });
}

type Piece = { text: string } | { tag: string; close: boolean };

function pieces(source: string): Piece[] {
  const out: Piece[] = [];
  let at = 0;
  const text = (to: number) => to > at && out.push({ text: decode(source.slice(at, to)) });
  for (const m of source.matchAll(TAG)) {
    const tag = m[2].toLowerCase();
    if (!KEEP.has(tag) && !DROP.has(tag)) continue;
    text(m.index);
    at = m.index + m[0].length;
    if (KEEP.has(tag)) out.push({ tag, close: m[1] === "/" });
  }
  text(source.length);
  return out;
}

/** The description on one line, for a tooltip or a table cell. */
export function plain(source: string | undefined | null): string {
  if (!source) return "";
  return pieces(source)
    .map((p) => ("text" in p ? p.text : p.tag === "li" && !p.close ? " · " : ["ul", "ol", "p", "br"].includes(p.tag) ? " " : ""))
    .join("")
    .replace(/[ \t]+/g, " ")
    .trim();
}

function build(source: string): Node[] {
  const root = document.createDocumentFragment();
  const open: { tag: string; node: Node }[] = [];
  const top = () => (open.length ? open[open.length - 1] : { tag: "", node: root as Node });
  for (const p of pieces(source)) {
    if ("text" in p) {
      const within = top().tag;
      // Line breaks between the items of a list are how the file is laid out, not text.
      if ((within === "ul" || within === "ol") && !p.text.trim()) continue;
      top().node.appendChild(document.createTextNode(within === "li" || within === "p" ? p.text.replace(/^\s*\n|\n\s*$/g, "") : p.text));
    } else if (p.tag === "br") {
      top().node.appendChild(document.createElement("br"));
    } else if (!p.close) {
      // An item that was never closed ends where the next one starts.
      if (p.tag === "li" && top().tag === "li") open.pop();
      const node = document.createElement(p.tag);
      top().node.appendChild(node);
      open.push({ tag: p.tag, node });
    } else {
      const i = open.map((o) => o.tag).lastIndexOf(p.tag);
      if (i >= 0) open.length = i;
    }
  }
  // A list of nodes, which the page can swap as a whole when the text changes.
  return Array.from(root.childNodes);
}

export default function Markup(props: { text: string; className?: string }) {
  const box = useRef<HTMLDivElement>(null);
  // The nodes are built by hand, so they are put in by hand: swapped as a whole when the text changes.
  useLayoutEffect(() => {
    box.current?.replaceChildren(...build(props.text));
  }, [props.text]);
  return <div ref={box} className={props.className} />;
}
