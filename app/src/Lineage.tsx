import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";
import type { DefRef, Related } from "./Definition";

/** A class as the diagram draws it. */
type Box = { ref?: DefRef; label: string; x: number; y: number; w: number; kind: "self" | "kin" | "near" | "more" | "rest" | "add"; abstract: boolean; own: boolean; count: number; more: boolean; tip?: string };
/** An association drawn: the line, its arrowhead and how many of the class next to it there are. */
type Link = { d: string; head: string; mult: string; x: number; y: number; end: "start" | "end"; tip: string };

const H = 26;
const GAP = 8;
/** Room between two levels: the line and the arrowhead. */
const LEVEL = 24;
const PAD = 12;
/** Children shown before the rest is folded into one box. */
const FOLD = 14;
/** The same for the associated classes on one side of a class. */
const NEAR_FOLD = 6;
/** Between a class and the ones associated with it: the line, the arrowhead and the multiplicity. */
const GUTTER = 64;
const NEAR_GAP = 6;
const SHOW_NEAR = "cimlens.lineage.associations";

let ruler: CanvasRenderingContext2D | null = null;
const measure = (text: string, font: string) => {
  ruler ??= document.createElement("canvas").getContext("2d");
  if (!ruler) return text.length * 7.3;
  ruler.font = font;
  return ruler.measureText(text).width;
};

const SWATCH = "ml-2 mr-[3px] inline-block size-2.5 rounded-[2px] border border-muted-foreground align-[-1px] first:ml-0";
const DASHED = "fill-none stroke-muted-foreground stroke-1";

/**
 * The line of inheritance of a class as a diagram: what it is a kind of above, the kinds of
 * it below. A tree by construction, so it is laid out as one and no line crosses a box.
 * Beside each class of the line stand the classes its associations lead to: on the left
 * those that refer to it, on the right those it refers to, as the files write it.
 */
export default function Lineage(props: {
  iri: string;
  name: string;
  abstract: boolean;
  count: number;
  /** Superclasses, nearest first. */
  parents: DefRef[];
  subclasses: DefRef[];
  related: Related[];
  isOwn: (iri: string) => boolean;
  selfOwn: boolean;
  onOpen: (iri: string) => void;
  /** Offered in the studio: a new class inheriting from this one. */
  onSubclass?: () => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(640);
  const [all, setAll] = useState(false);
  const [allNear, setAllNear] = useState(false);
  const [near, setNear] = useState(() => localStorage.getItem(SHOW_NEAR) !== "0");
  const showNear = (on: boolean) => {
    setNear(on);
    localStorage.setItem(SHOW_NEAR, on ? "1" : "0");
  };
  const [font, setFont] = useState("12px ui-monospace, monospace");
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    const family = getComputedStyle(el).fontFamily;
    setFont(`12px ${family}`);
    setWidth(el.clientWidth || 640);
    const watch = new ResizeObserver(() => setWidth(el.clientWidth || 640));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  const { iri, name, abstract, count, parents, subclasses, related, isOwn, selfOwn } = props;
  const canAdd = !!props.onSubclass;
  const layout = useMemo(() => {
    const wide = Math.max(240, width);
    const size = (label: string, count: number, more: boolean) => Math.ceil(measure(label, font) * 1.04 + (count > 0 ? measure(` ${count.toLocaleString()}`, font) + 6 : 0) + (more ? 14 : 0) + 20);
    const kin = (r: DefRef): Box => ({ ref: r, label: r.name, x: 0, y: 0, w: size(r.name, r.count, r.subs > 0), kind: "kin", abstract: r.abstract, own: isOwn(r.iri), count: r.count, more: r.subs > 0 });
    const boxes: Box[] = [];
    const lines: string[] = [];
    const heads: [number, number][] = [];
    const links: Link[] = [];
    // Root first, down to the class itself.
    const chain: Box[] = [...parents].reverse().map(kin);
    for (const b of chain) b.more = false;
    chain.push({ label: name, x: 0, y: 0, w: size(name, count, false), kind: "self", abstract, own: selfOwn, count, more: false });
    const iris = [...parents.map((p) => p.iri).reverse(), iri];

    // The classes beside each one of the line: one box per class and side, however many associations lead there.
    type Near = { box: Box; mult: string; tip: string };
    const beside = (at: string, out: boolean): Near[] => {
      if (!near) return [];
      const byClass = new Map<string, Related[]>();
      for (const r of related) {
        if (r.at !== at || r.out !== out) continue;
        byClass.set(r.class.iri, [...(byClass.get(r.class.iri) ?? []), r]);
      }
      const owner = at.split("#").pop() ?? at;
      const found = [...byClass.values()]
        .sort((a, b) => a[0].class.name.localeCompare(b[0].class.name))
        .map((rs): Near => {
          const c = rs[0].class;
          const roles = rs.map((r) => `${owner}.${r.role}${r.mult ? ` ${r.mult}` : ""}${r.back ? ` (${r.back} the other way)` : ""}`);
          const tip = `${c.name}\n${out ? `${owner} refers to it` : `Refers to ${owner}`}: ${roles.join(", ")}${c.count > 0 ? `\n${c.count.toLocaleString()} ${c.count === 1 ? "object" : "objects"} in the loaded model` : ""}`;
          return { box: { ...kin(c), w: size(c.name, c.count, false), kind: "near", more: false, tip }, mult: rs.length === 1 ? rs[0].mult : "", tip };
        });
      if (allNear || found.length <= NEAR_FOLD + 1) return found;
      const label = `+ ${found.length - NEAR_FOLD} more`;
      return [...found.slice(0, NEAR_FOLD), { box: { label, x: 0, y: 0, w: size(label, 0, false), kind: "rest", abstract: false, own: false, count: 0, more: false }, mult: "", tip: "" }];
    };
    const sides = iris.map((at) => [beside(at, false), beside(at, true)] as const);
    const stack = (side: Near[]) => side.length * H + Math.max(0, side.length - 1) * NEAR_GAP;
    const spine = Math.max(...chain.map((b) => b.w));
    const reach = (i: 0 | 1) => {
      const w = Math.max(0, ...sides.flatMap((s) => s[i].map((n) => n.box.w)));
      return w > 0 ? GUTTER + w : 0;
    };
    // Wider than the pane when the associated classes need it; the pane scrolls then.
    const full = Math.max(wide, spine + 2 * Math.max(reach(0), reach(1)) + 2 * PAD);
    const mid = full / 2;
    let y = PAD;
    let above = 0;
    chain.forEach((b, i) => {
      const tall = Math.max(H, stack(sides[i][0]), stack(sides[i][1]));
      b.x = mid - b.w / 2;
      b.y = y + (tall - H) / 2;
      if (i > 0) {
        lines.push(`M${mid} ${b.y}V${above + 9}`);
        heads.push([mid, above]);
      }
      above = b.y + H;
      boxes.push(b);
      const cy = b.y + H / 2;
      sides[i].forEach((side, right) => {
        let top = y + (tall - stack(side)) / 2;
        for (const n of side) {
          const k = n.box;
          k.x = right ? mid + spine / 2 + GUTTER : mid - spine / 2 - GUTTER - k.w;
          k.y = top;
          top += H + NEAR_GAP;
          boxes.push(k);
          // Always drawn left to right: that is the way the reference points.
          const x1 = right ? b.x + b.w : k.x + k.w;
          const x2 = right ? k.x : b.x;
          const y1 = right ? cy : k.y + H / 2;
          const y2 = right ? k.y + H / 2 : cy;
          const bend = (x1 + x2) / 2;
          links.push({
            d: `M${x1} ${y1}C${bend} ${y1} ${bend} ${y2} ${x2} ${y2}`,
            head: k.kind === "rest" ? "" : `M${x2 - 6} ${y2 - 3.5}L${x2} ${y2}L${x2 - 6} ${y2 + 3.5}`,
            mult: n.mult,
            x: right ? k.x - 9 : k.x + k.w + 4,
            y: k.y + H / 2 - 4,
            end: right ? "end" : "start",
            tip: n.tip,
          });
        }
      });
      y += tall + LEVEL;
    });
    const self = chain[chain.length - 1];

    const sorted = [...subclasses].sort((a, b) => a.name.localeCompare(b.name));
    const shown = all || sorted.length <= FOLD + 1 ? sorted : sorted.slice(0, FOLD);
    const kids: Box[] = shown.map(kin);
    if (shown.length < sorted.length) {
      const label = `+ ${sorted.length - shown.length} more`;
      kids.push({ label, x: 0, y: 0, w: size(label, 0, false), kind: "more", abstract: false, own: false, count: 0, more: false });
    }
    if (canAdd) {
      const label = "+ Subclass";
      kids.push({ label, x: 0, y: 0, w: size(label, 0, false), kind: "add", abstract: false, own: true, count: 0, more: false });
    }
    if (kids.length === 0) return { boxes, lines, heads, links, height: y - LEVEL + PAD, wide: full };

    // Rows as wide as the pane allows. With several, a rail down the left feeds each row.
    const rail = PAD + 4;
    const room = full - 2 * PAD - 16;
    const rows: Box[][] = [[]];
    let used = 0;
    for (const k of kids) {
      if (rows[rows.length - 1].length > 0 && used + k.w > room) {
        rows.push([]);
        used = 0;
      }
      rows[rows.length - 1].push(k);
      used += k.w + GAP;
    }
    const several = rows.length > 1;
    const below = self.y + H;
    heads.push([mid, below]);
    let top = y + 6;
    rows.forEach((row, r) => {
      const total = row.reduce((sum, k) => sum + k.w, 0) + GAP * (row.length - 1);
      let x = several ? rail + 16 : mid - total / 2;
      const bus = top - 10;
      for (const k of row) {
        k.x = x;
        k.y = top;
        x += k.w + GAP;
        boxes.push(k);
        lines.push(`M${k.x + k.w / 2} ${top}V${bus}`);
      }
      const first = row[0].x + row[0].w / 2;
      const last = row[row.length - 1].x + row[row.length - 1].w / 2;
      if (several) {
        lines.push(`M${rail} ${bus}H${Math.max(last, r === 0 ? mid : last)}`);
      } else {
        lines.push(`M${Math.min(first, mid)} ${bus}H${Math.max(last, mid)}`);
      }
      if (r === 0) lines.push(`M${mid} ${below + 9}V${bus}`);
      if (several && r === rows.length - 1 && r > 0) lines.push(`M${rail} ${y - 4}V${bus}`);
      top += H + 18;
    });
    return { boxes, lines, heads, links, height: top - 18 + PAD, wide: full };
  }, [width, font, all, allNear, near, iri, name, abstract, count, parents, subclasses, related, isOwn, selfOwn, canAdd]);

  const act = (b: Box) => {
    if (b.kind === "more") setAll(true);
    else if (b.kind === "rest") setAllNear(true);
    else if (b.kind === "add") props.onSubclass?.();
    else if (b.ref) props.onOpen(b.ref.iri);
  };
  const tip = (b: Box) => {
    if (b.kind === "more") return "Show all subclasses";
    if (b.kind === "rest") return "Show all associated classes";
    if (b.tip) return b.tip;
    if (b.kind === "add") return `A new class of your own that inherits from ${props.name}`;
    const parts = [b.abstract ? "Abstract class" : "Class"];
    if (b.own) parts.push("of your project");
    if (b.count > 0) parts.push(`${b.count.toLocaleString()} ${b.count === 1 ? "object" : "objects"} in the loaded model`);
    if (b.more && b.ref) parts.push(`${b.ref.subs} ${b.ref.subs === 1 ? "subclass" : "subclasses"}`);
    return `${b.label}\n${parts.join(" · ")}`;
  };

  return (
    <div className="mt-1 mb-0.5 overflow-x-auto rounded-md border bg-muted" ref={host}>
      <svg className="block" width={layout.wide} height={layout.height} role="img" aria-label={`Inheritance of ${props.name}`}>
        {layout.lines.map((d, i) => (
          <path key={i} className={DASHED} d={d} />
        ))}
        {layout.links.map((l, i) => (
          <g key={i}>
            <title>{l.tip}</title>
            <path className={cn(DASHED, "[stroke-dasharray:5_3]")} d={l.d} />
            {l.head ? <path className={DASHED} d={l.head} /> : null}
            {l.mult ? (
              <text className="fill-muted-foreground text-[10px] select-none" x={l.x} y={l.y} textAnchor={l.end}>
                {l.mult}
              </text>
            ) : null}
          </g>
        ))}
        {layout.heads.map(([x, y], i) => (
          <path key={i} className="fill-background stroke-muted-foreground stroke-1 [stroke-linejoin:round]" d={`M${x} ${y}l5.5 9h-11z`} />
        ))}
        {layout.boxes.map((b, i) => {
          const folded = b.kind === "more" || b.kind === "rest";
          const link = b.kind !== "self";
          return (
            <g key={`${b.kind}:${i}`} className={cn("group/box", link && "cursor-pointer")} transform={`translate(${b.x} ${b.y})`} onClick={() => act(b)}>
              <title>{tip(b)}</title>
              <rect
                className={cn(
                  b.kind === "self" ? "fill-selected stroke-primary stroke-[1.5]" : b.own ? "fill-own-tint stroke-own" : "fill-background stroke-[color-mix(in_srgb,var(--muted-foreground)_60%,var(--border))]",
                  folded || b.kind === "add" ? "[stroke-dasharray:2_3]" : b.abstract && "[stroke-dasharray:4_3]",
                  link && "group-hover/box:fill-selected group-hover/box:stroke-primary",
                )}
                width={b.w}
                height={H}
                rx="5"
              />
              <text
                className={cn(
                  "text-[12px] select-none",
                  b.kind === "add" ? "fill-own" : folded ? "fill-muted-foreground" : b.kind === "near" ? "fill-[color-mix(in_srgb,var(--foreground)_75%,var(--muted-foreground))]" : "fill-foreground",
                  b.abstract && "italic",
                  b.kind === "self" && "font-semibold",
                )}
                x="10"
                y="17"
              >
                {b.label}
                {b.count > 0 ? (
                  <tspan className="fill-muted-foreground text-xs font-normal not-italic" dx="6">
                    {b.count.toLocaleString()}
                  </tspan>
                ) : null}
                {b.more ? (
                  <tspan className="fill-primary font-semibold not-italic" dx="6">
                    +
                  </tspan>
                ) : null}
              </text>
            </g>
          );
        })}
      </svg>
      <p className="m-0 px-2.5 pt-1 pb-1.5 text-xs text-muted-foreground">
        <span className={cn(SWATCH, "border-primary bg-selected")} /> this class <span className={cn(SWATCH, "border-dashed")} /> abstract
        {layout.boxes.some((b) => b.own) ? (
          <>
            {" "}
            <span className={cn(SWATCH, "border-own bg-own-tint")} /> yours
          </>
        ) : null}
        {layout.boxes.some((b) => b.count > 0) ? " · numbers: objects in the loaded model" : null}
        {layout.boxes.some((b) => b.more) ? (
          <>
            {" "}
            · <span className="font-semibold text-primary">+</span> has subclasses of its own
          </>
        ) : null}
        {props.related.length > 0 ? (
          <Hint text="Beside each class, the classes its associations lead to: on the left those that refer to it, on the right those it refers to, as the files write it. The number says how many of them one object has.">
            <label className="float-right inline-flex cursor-pointer items-center gap-1">
              <Checkbox className="size-3 [&_svg]:size-2.5" checked={near} onCheckedChange={(on) => showNear(on === true)} /> associated classes
            </label>
          </Hint>
        ) : null}
      </p>
    </div>
  );
}
