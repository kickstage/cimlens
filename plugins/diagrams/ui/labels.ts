/**
 * Where the names of a diagram go. The layout a model brings says where its
 * symbols and lines are and, more often than not, nothing about their names;
 * these are put where there is room: beside a symbol on the side that is free,
 * along the longest stretch of a line, at an end of a busbar. A name that fits
 * nowhere is tried smaller and then left out; it still shows on pointing.
 */

export type Placed = { x: number; y: number; anchor: "start" | "middle" | "end"; size: number };

type Item = {
  class: string;
  label: string;
  text: string | null;
  res: number | null;
  /** In the window's coordinates: y grows downwards. */
  points: [number, number][];
  minor: boolean;
  node: boolean;
};

type Rect = [x0: number, y0: number, x1: number, y1: number];
/** What a name must keep clear of (`hard`: a symbol or another name) or should (`hard` false: a line). */
type Thing = { owner: number; hard: boolean; rect: Rect; seg?: [number, number, number, number]; reach: number };

/** The width of a letter against its height, on average, in the font the diagram is written in. */
const LETTER = 0.56;

/** Whether the stretch from a to b passes through the rectangle, widened by `reach`. */
function crosses(seg: [number, number, number, number], r: Rect, reach: number): boolean {
  const [ax, ay, bx, by] = seg;
  const [x0, y0, x1, y1] = [r[0] - reach, r[1] - reach, r[2] + reach, r[3] + reach];
  let [t0, t1] = [0, 1];
  const [dx, dy] = [bx - ax, by - ay];
  for (const [p, q] of [
    [-dx, ax - x0],
    [dx, x1 - ax],
    [-dy, ay - y0],
    [dy, y1 - ay],
  ]) {
    if (p === 0) {
      if (q < 0) return false;
      continue;
    }
    const t = q / p;
    if (p < 0) {
      if (t > t1) return false;
      if (t > t0) t0 = t;
    } else {
      if (t < t0) return false;
      if (t < t1) t1 = t;
    }
  }
  return true;
}

/** What is where, by squares of the plane, so that a name is held against its neighbours only. */
class Plane {
  private cells = new Map<string, Thing[]>();
  constructor(private size: number) {}

  private keys(r: Rect): string[] {
    const out: string[] = [];
    const [c0, r0, c1, r1] = [Math.floor(r[0] / this.size), Math.floor(r[1] / this.size), Math.floor(r[2] / this.size), Math.floor(r[3] / this.size)];
    // A line across the whole diagram would fill thousands of squares; it is kept by its ends and middle instead.
    if ((c1 - c0 + 1) * (r1 - r0 + 1) > 4096) return ["far"];
    for (let c = c0; c <= c1; c++) for (let w = r0; w <= r1; w++) out.push(`${c},${w}`);
    return out;
  }

  add(t: Thing) {
    for (const k of this.keys(t.rect)) {
      const cell = this.cells.get(k);
      if (cell) cell.push(t);
      else this.cells.set(k, [t]);
    }
  }

  /** How badly a name at `r` sits: Infinity where it covers a symbol or a name, else the lines it crosses. */
  cost(r: Rect, owner: number): number {
    const seen = new Set<Thing>();
    let lines = 0;
    for (const k of [...this.keys(r), "far"]) {
      for (const t of this.cells.get(k) ?? []) {
        if (t.owner === owner || seen.has(t)) continue;
        seen.add(t);
        const hit = t.seg ? crosses(t.seg, r, t.reach) : r[0] < t.rect[2] && r[2] > t.rect[0] && r[1] < t.rect[3] && r[3] > t.rect[1];
        if (!hit) continue;
        if (t.hard) return Infinity;
        lines++;
      }
    }
    return lines;
  }
}

/** A name written at (x, y), which is the left, middle or right end of its baseline. */
type Spot = { x: number; y: number; anchor: Placed["anchor"] };

const rectOf = (s: Spot, width: number, size: number): Rect => {
  const x0 = s.anchor === "start" ? s.x : s.anchor === "end" ? s.x - width : s.x - width / 2;
  // Letters stand on the baseline and reach a little below it.
  return [x0, s.y - size * 0.8, x0 + width, s.y + size * 0.25];
};

/** Around a symbol: to the right as one reads, then the other sides, then the corners. */
function aroundSymbol(x: number, y: number, half: number, size: number): Spot[] {
  const gap = half + size * 0.3;
  const mid = y + size * 0.3;
  const above = y - half - size * 0.45;
  const below = y + half + size * 0.95;
  return [
    { x: x + gap, y: mid, anchor: "start" },
    { x: x - gap, y: mid, anchor: "end" },
    { x, y: above, anchor: "middle" },
    { x, y: below, anchor: "middle" },
    { x: x + gap, y: above, anchor: "start" },
    { x: x + gap, y: below, anchor: "start" },
    { x: x - gap, y: above, anchor: "end" },
    { x: x - gap, y: below, anchor: "end" },
  ];
}

/** Along a line: beside its stretches, the longest first, at the middle and then the quarters. */
function alongLine(points: [number, number][], size: number, clear: number): Spot[] {
  const parts = points.slice(1).map((b, i) => ({ a: points[i], b, length: Math.hypot(b[0] - points[i][0], b[1] - points[i][1]) }));
  parts.sort((p, q) => q.length - p.length);
  const out: Spot[] = [];
  for (const { a, b } of parts.slice(0, 3)) {
    const flat = Math.abs(b[0] - a[0]) >= Math.abs(b[1] - a[1]);
    for (const t of [0.5, 0.3, 0.7]) {
      const [x, y] = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
      if (flat) {
        out.push({ x, y: y - clear - size * 0.3, anchor: "middle" }, { x, y: y + clear + size * 0.85, anchor: "middle" });
      } else {
        out.push({ x: x + clear + size * 0.3, y: y + size * 0.3, anchor: "start" }, { x: x - clear - size * 0.3, y: y + size * 0.3, anchor: "end" });
      }
    }
  }
  return out;
}

/** At the ends of a busbar, outside it, then beside its ends. */
function atEnds(points: [number, number][], size: number, clear: number): Spot[] {
  const [a, b] = [points[0], points[points.length - 1]];
  const flat = Math.abs(b[0] - a[0]) >= Math.abs(b[1] - a[1]);
  const [first, last] = (flat ? a[0] <= b[0] : a[1] <= b[1]) ? [a, b] : [b, a];
  const gap = clear + size * 0.3;
  if (flat) {
    return [
      { x: first[0] - gap, y: first[1] + size * 0.3, anchor: "end" },
      { x: last[0] + gap, y: last[1] + size * 0.3, anchor: "start" },
      { x: first[0], y: first[1] - gap, anchor: "start" },
      { x: last[0], y: last[1] - gap, anchor: "end" },
      { x: first[0], y: first[1] + gap + size * 0.7, anchor: "start" },
      { x: last[0], y: last[1] + gap + size * 0.7, anchor: "end" },
    ];
  }
  return [
    { x: first[0], y: first[1] - gap, anchor: "middle" },
    { x: last[0], y: last[1] + gap + size * 0.7, anchor: "middle" },
    { x: first[0] + gap, y: first[1] + size * 0.8, anchor: "start" },
    { x: first[0] - gap, y: first[1] + size * 0.8, anchor: "end" },
    { x: last[0] + gap, y: last[1], anchor: "start" },
    { x: last[0] - gap, y: last[1], anchor: "end" },
  ];
}

/** The room a placed name takes, as left, top, right and bottom. */
export const extent = (at: Placed, text: string): Rect => rectOf(at, text.length * at.size * LETTER, at.size);

/**
 * The place of each shape's name, by the shape's index; null where it has none
 * or none fits. `unit` is the size of a symbol.
 */
export function placeLabels(items: Item[], unit: number): (Placed | null)[] {
  const u = unit;
  const plane = new Plane(4 * u);
  const out: (Placed | null)[] = items.map(() => null);
  const single = (s: Item) => s.points.length === 1;
  /** How far a symbol reaches from its point. A transformer is two circles in a row, turned as the layout says. */
  const half = (s: Item) => (s.minor ? 0.2 : s.node ? 0.2 : s.class === "PowerTransformer" ? 0.75 : 0.5) * u;

  // What is drawn, and so is in the way of names.
  items.forEach((s, i) => {
    if (single(s)) {
      if (s.text != null && s.res == null) return;
      const [x, y] = s.points[0];
      const h = half(s);
      plane.add({ owner: i, hard: true, rect: [x - h, y - h, x + h, y + h], reach: 0 });
      return;
    }
    // A busbar is as much in the way as a symbol; a line may be crossed where nothing else is free.
    const reach = (s.node ? 0.2 : 0.06) * u;
    for (let k = 1; k < s.points.length; k++) {
      const [a, b] = [s.points[k - 1], s.points[k]];
      plane.add({ owner: i, hard: s.node, seg: [a[0], a[1], b[0], b[1]], rect: [Math.min(a[0], b[0]) - reach, Math.min(a[1], b[1]) - reach, Math.max(a[0], b[0]) + reach, Math.max(a[1], b[1]) + reach], reach });
    }
  });

  const put = (i: number, spot: Spot, width: number, size: number) => {
    out[i] = { ...spot, size };
    plane.add({ owner: i, hard: true, rect: rectOf(spot, width, size), reach: 0 });
  };
  /** Take the first spot that covers nothing, else the one crossing the fewest lines; smaller letters before giving up. */
  const settle = (i: number, text: string, sizes: number[], spots: (size: number) => Spot[]) => {
    for (const size of sizes) {
      const width = text.length * size * LETTER;
      let best: Spot | undefined;
      let least = Infinity;
      for (const spot of spots(size)) {
        const cost = plane.cost(rectOf(spot, width, size), i);
        if (cost < least) [least, best] = [cost, spot];
        if (cost === 0) break;
      }
      // A name across a line or two still reads; across more it only adds to the tangle.
      if (best && least <= 2) return put(i, best, width, size);
    }
  };

  // Text the layout itself places stays where it is, and the rest keeps clear of it.
  items.forEach((s, i) => {
    if (s.text == null) return;
    const size = 0.5 * u;
    const mid = s.points[Math.floor((s.points.length - 1) / 2)];
    const spot: Spot = single(s) ? { x: mid[0] + (s.res == null ? 0 : 0.65 * u), y: mid[1] + 0.2 * u, anchor: "start" } : { x: mid[0], y: mid[1] - 0.25 * u, anchor: "middle" };
    put(i, spot, s.text.length * size * LETTER, size);
  });

  const named = (s: Item) => s.text == null && !!s.label && !s.minor && s.class !== "Terminal";
  // Equipment first: its names say the most. Then the busbars, then the lines between them.
  items.forEach((s, i) => {
    if (!named(s) || !single(s) || s.node) return;
    const [x, y] = s.points[0];
    settle(i, s.label, [0.5 * u, 0.38 * u], (size) => aroundSymbol(x, y, half(s), size));
  });
  items.forEach((s, i) => {
    if (!named(s) || single(s) || !s.node) return;
    settle(i, s.label, [0.55 * u, 0.42 * u], (size) => [...atEnds(s.points, size, 0.2 * u), ...alongLine(s.points, size, 0.25 * u)]);
  });
  items.forEach((s, i) => {
    if (!named(s) || single(s) || s.node) return;
    settle(i, s.label, [0.5 * u, 0.38 * u], (size) => alongLine(s.points, size, 0.1 * u));
  });
  return out;
}
