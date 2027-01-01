import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Minus, Plus } from "lucide-react";
import { Hint } from "@/components/hint";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { useEvent } from "@/lib/hooks";
import { cn } from "@/lib/utils";

export type GeoSite = { res: number; name: string; class: string; kv: number; x: number; y: number };
export type GeoLine = { res: number; name: string; class: string; kv: number; dc: boolean; routed: boolean; approx: boolean; pts: number[] };
export type Geo = {
  geographic: boolean;
  crs: string[];
  sites: GeoSite[];
  lines: GeoLine[];
  locations: number;
  substations: number;
  segments: number;
  segments_unplaced: number;
};

/** Voltage bands, highest first; a band is drawn over the ones after it. */
const BANDS = [
  { id: "dc", label: "DC", from: Infinity, color: "#c23fb0", width: 2, radius: 4 },
  { id: "ehv", label: "380 kV and above", from: 330, color: "#e0392b", width: 2, radius: 4.5 },
  { id: "hv", label: "220 to 330 kV", from: 200, color: "#2e9e4f", width: 1.7, radius: 3.8 },
  { id: "sub", label: "110 to 150 kV", from: 100, color: "#2f7fd6", width: 1.3, radius: 3 },
  { id: "mv", label: "below 110 kV", from: 1e-9, color: "#b3862f", width: 1, radius: 2.3 },
  { id: "none", label: "voltage unknown", from: -Infinity, color: "#8b949e", width: 1, radius: 2.3 },
] as const;
const bandOf = (kv: number, dc: boolean) => (dc ? 0 : BANDS.findIndex((b, i) => i > 0 && kv >= b.from));

type Shape = { xy: Float64Array; box: [number, number, number, number] };
type Site = GeoSite & { px: number; py: number; band: number };
type Line = GeoLine & Shape & { band: number };
type Hit = { kind: "site"; site: Site } | { kind: "line"; line: Line };

const boxOf = (xy: Float64Array): [number, number, number, number] => {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (let i = 0; i < xy.length; i += 2) {
    x0 = Math.min(x0, xy[i]);
    x1 = Math.max(x1, xy[i]);
    y0 = Math.min(y0, xy[i + 1]);
    y1 = Math.max(y1, xy[i + 1]);
  }
  return [x0, y0, x1, y1];
};

/** Longitude and latitude on the unit square of the Web Mercator projection. */
const mercator = (lon: number, lat: number): [number, number] => {
  const phi = (Math.max(-85, Math.min(85, lat)) * Math.PI) / 180;
  return [(lon + 180) / 360, 0.5 - Math.asinh(Math.tan(phi)) / (2 * Math.PI)];
};

type Outline = { land: Shape[]; borders: Shape[] };
let outline: Promise<Outline> | undefined;
/** Land and borders of the world, read once and only when a map is opened. */
const loadOutline = () =>
  (outline ??= import("world-atlas/countries-50m.json").then(({ default: topo }) => {
    const [sx, sy] = topo.transform.scale;
    const [tx, ty] = topo.transform.translate;
    const arcs = topo.arcs.map((arc) => {
      const xy = new Float64Array(arc.length * 2);
      let [x, y] = [0, 0];
      arc.forEach(([dx, dy], i) => {
        x += dx;
        y += dy;
        [xy[2 * i], xy[2 * i + 1]] = mercator(x * sx + tx, y * sy + ty);
      });
      return xy;
    });
    const land: Shape[] = [];
    for (const geometry of topo.objects.land.geometries) {
      for (const ring of geometry.arcs.flat()) {
        const xy: number[] = [];
        for (const index of ring) {
          const arc = arcs[index < 0 ? ~index : index];
          // Arcs share their end points; a negative index runs the arc backwards.
          for (let n = xy.length ? 1 : 0; n < arc.length / 2; n++) {
            const at = index < 0 ? arc.length / 2 - 1 - n : n;
            xy.push(arc[2 * at], arc[2 * at + 1]);
          }
        }
        const shape = new Float64Array(xy);
        land.push({ xy: shape, box: boxOf(shape) });
      }
    }
    return { land, borders: arcs.map((xy) => ({ xy, box: boxOf(xy) })) };
  }));

/** What floats over the map: the name under the pointer, the legend, the object picked. */
const FLOAT = "absolute rounded-md border bg-background shadow-[0_2px_8px_rgba(0,0,0,0.12)]";

/**
 * The located part of the model: substations as dots, lines along their route
 * or straight between their ends, coloured by voltage. Drag to move, scroll to
 * zoom; a click picks an object, a double click opens it.
 */
function GeoMap(props: {
  geo: Geo;
  focus: number | null;
  onSelect: (res: number) => void;
  /** A right click on a station, its name or a line. */
  onMenu?: (res: number, label: string, tag: string) => void;
}) {
  const { geo } = props;
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const tip = useRef<HTMLDivElement>(null);
  // What changes with every frame of a drag or a zoom is kept out of rendering: the canvas is drawn from these.
  const size = useRef({ w: 800, h: 600 });
  /** Centre in projected units and pixels per unit. */
  const view = useRef({ cx: 0.5, cy: 0.5, k: 1 });
  const background = useRef<Outline | null>(null);
  /** Where the pointer is while it is over something, for the name beside it. */
  const pointer = useRef({ x: 0, y: 0 });
  const [hidden, setHidden] = useState<Record<string, boolean>>({});
  const [hover, setHoverHit] = useState<Hit | null>(null);
  const [picked, setPicked] = useState<Hit | null>(null);
  /** Where the last drawing put the station names, so that a name can be pointed at like its dot. */
  const named = useRef<{ span: [number, number, number, number]; site: Site }[]>([]);

  const { sites, lines } = useMemo(() => {
    const project = (x: number, y: number): [number, number] => (geo.geographic ? mercator(x, y) : [x, -y]);
    const sites: Site[] = geo.sites
      .map((s) => {
        const [px, py] = project(s.x, s.y);
        return { ...s, px, py, band: bandOf(s.kv, false) };
      })
      // Drawn in this order, so the highest voltage ends up on top.
      .sort((a, b) => b.band - a.band);
    const lines: Line[] = geo.lines
      .map((l) => {
        const xy = new Float64Array(l.pts.length);
        for (let i = 0; i < l.pts.length; i += 2) [xy[i], xy[i + 1]] = project(l.pts[i], l.pts[i + 1]);
        return { ...l, xy, box: boxOf(xy), band: bandOf(l.kv, l.dc) };
      })
      .sort((a, b) => b.band - a.band);
    return { sites, lines };
  }, [geo]);
  const counts = useMemo(() => BANDS.map((_, i) => ({ sites: sites.filter((s) => s.band === i).length, lines: lines.filter((l) => l.band === i).length })), [sites, lines]);
  const shown = (band: number) => !hidden[BANDS[band].id];

  const draw = useEvent(() => {
    const el = canvas.current;
    if (!el || !box.current) return;
    const { w, h } = size.current;
    const v = view.current;
    const ratio = window.devicePixelRatio || 1;
    if (el.width !== Math.round(w * ratio) || el.height !== Math.round(h * ratio)) {
      el.width = Math.round(w * ratio);
      el.height = Math.round(h * ratio);
    }
    const ctx = el.getContext("2d")!;
    const css = getComputedStyle(box.current);
    const tone = (name: string) => css.getPropertyValue(name).trim();
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = tone("--map-sea");
    ctx.fillRect(0, 0, w, h);
    const X = (x: number) => (x - v.cx) * v.k + w / 2;
    const Y = (y: number) => (y - v.cy) * v.k + h / 2;
    const seen: [number, number, number, number] = [v.cx - w / 2 / v.k, v.cy - h / 2 / v.k, v.cx + w / 2 / v.k, v.cy + h / 2 / v.k];
    const inView = (b: [number, number, number, number]) => b[2] >= seen[0] && b[0] <= seen[2] && b[3] >= seen[1] && b[1] <= seen[3];
    const trace = (xy: Float64Array) => {
      ctx.moveTo(X(xy[0]), Y(xy[1]));
      for (let i = 2; i < xy.length; i += 2) ctx.lineTo(X(xy[i]), Y(xy[i + 1]));
    };

    const world = background.current;
    if (world) {
      ctx.beginPath();
      for (const ring of world.land) {
        if (!inView(ring.box)) continue;
        trace(ring.xy);
        ctx.closePath();
      }
      ctx.fillStyle = tone("--map-land");
      ctx.fill("evenodd");
      ctx.beginPath();
      for (const arc of world.borders) if (inView(arc.box)) trace(arc.xy);
      ctx.strokeStyle = tone("--map-border");
      ctx.lineWidth = 1;
      ctx.stroke();
    }

    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    for (let band = BANDS.length - 1; band >= 0; band--) {
      if (!shown(band)) continue;
      // Links to a point that was only placed between its neighbours are dashed.
      for (const approx of [false, true]) {
        ctx.beginPath();
        for (const line of lines) if (line.band === band && line.approx === approx && inView(line.box)) trace(line.xy);
        ctx.setLineDash(approx ? [5, 4] : []);
        ctx.strokeStyle = BANDS[band].color;
        ctx.lineWidth = BANDS[band].width;
        ctx.stroke();
      }
    }
    ctx.setLineDash([]);

    const mark = picked;
    const over = hover;
    for (const hit of [mark, over]) {
      if (hit?.kind !== "line" || !shown(hit.line.band)) continue;
      ctx.beginPath();
      trace(hit.line.xy);
      ctx.strokeStyle = tone("--foreground");
      ctx.lineWidth = BANDS[hit.line.band].width + 2.5;
      ctx.stroke();
      ctx.strokeStyle = BANDS[hit.line.band].color;
      ctx.lineWidth = BANDS[hit.line.band].width;
      ctx.stroke();
    }

    const visible: Site[] = [];
    named.current = [];
    ctx.lineWidth = 1;
    ctx.strokeStyle = tone("--map-land");
    for (const site of sites) {
      if (!shown(site.band) || site.px < seen[0] || site.px > seen[2] || site.py < seen[1] || site.py > seen[3]) continue;
      visible.push(site);
      ctx.beginPath();
      ctx.arc(X(site.px), Y(site.py), BANDS[site.band].radius, 0, 2 * Math.PI);
      ctx.fillStyle = BANDS[site.band].color;
      ctx.fill();
      ctx.stroke();
    }
    for (const hit of [mark, over]) {
      if (hit?.kind !== "site" || !shown(hit.site.band)) continue;
      ctx.beginPath();
      ctx.arc(X(hit.site.px), Y(hit.site.py), BANDS[hit.site.band].radius + 3, 0, 2 * Math.PI);
      ctx.strokeStyle = tone("--foreground");
      ctx.lineWidth = 2;
      ctx.stroke();
    }

    // Names once the stations on screen are few enough to read them; the highest voltage gets its place first.
    if (visible.length <= 160) {
      ctx.font = `11px ${css.fontFamily}`;
      ctx.textBaseline = "middle";
      ctx.lineWidth = 3;
      ctx.strokeStyle = tone("--map-land");
      ctx.fillStyle = tone("--foreground");
      const taken: [number, number, number, number][] = [];
      for (const site of visible.reverse()) {
        const x = X(site.px) + BANDS[site.band].radius + 4;
        const y = Y(site.py);
        const span: [number, number, number, number] = [x, y - 7, x + ctx.measureText(site.name).width, y + 7];
        if (taken.some((t) => span[0] < t[2] && span[2] > t[0] && span[1] < t[3] && span[3] > t[1])) continue;
        taken.push(span);
        named.current.push({ span, site });
        ctx.strokeText(site.name, x, y);
        ctx.fillText(site.name, x, y);
      }
    }
  });

  const frame = useRef(0);
  /** Draw at the next frame; asked for by whatever changed what the canvas shows. */
  const redraw = useEvent(() => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(draw);
  });
  const setView = (v: { cx: number; cy: number; k: number }) => {
    view.current = v;
    redraw();
  };
  const placeTip = () => {
    if (!tip.current) return;
    tip.current.style.left = `${Math.min(pointer.current.x + 14, size.current.w - 220)}px`;
    tip.current.style.top = `${pointer.current.y + 14}px`;
  };
  /** What the pointer is over. It is rendered again only when that is another object; in between the name just follows the pointer. */
  const setHover = (hit: Hit | null, at?: { x: number; y: number }) => {
    if (at) pointer.current = at;
    placeTip();
    setHoverHit((was) => {
      const same = was && hit && (was.kind === "site" ? hit.kind === "site" && hit.site === was.site : hit.kind === "line" && hit.line === was.line);
      return same || was === hit ? was : hit;
    });
  };
  useLayoutEffect(placeTip, [hover]);

  // Whatever is drawn from what was rendered.
  useEffect(redraw, [redraw, sites, lines, hidden, hover, picked]);

  const fit = useEvent(() => {
    let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
    const grow = (x: number, y: number) => {
      x0 = Math.min(x0, x);
      x1 = Math.max(x1, x);
      y0 = Math.min(y0, y);
      y1 = Math.max(y1, y);
    };
    for (const s of sites) grow(s.px, s.py);
    for (const l of lines) (grow(l.box[0], l.box[1]), grow(l.box[2], l.box[3]));
    if (x0 > x1) return;
    const { w, h } = size.current;
    const span = Math.max(x1 - x0, 1e-9);
    const rise = Math.max(y1 - y0, 1e-9);
    setView({ cx: (x0 + x1) / 2, cy: (y0 + y1) / 2, k: Math.min((w - 80) / span, (h - 80) / rise) });
  });

  const zoom = useEvent((factor: number, at?: { x: number; y: number }) => {
    const { w, h } = size.current;
    const v = view.current;
    const x = at?.x ?? w / 2;
    const y = at?.y ?? h / 2;
    // The point under the pointer stays where it is.
    const wx = v.cx + (x - w / 2) / v.k;
    const wy = v.cy + (y - h / 2) / v.k;
    const k = Math.max(1e-6, Math.min(1e12, v.k * factor));
    setView({ cx: wx - (x - w / 2) / k, cy: wy - (y - h / 2) / k, k });
  });

  /** The site or line under a point of the canvas, sites first. */
  const hitAt = useEvent((x: number, y: number): Hit | null => {
    const { w, h } = size.current;
    const v = view.current;
    const wx = v.cx + (x - w / 2) / v.k;
    const wy = v.cy + (y - h / 2) / v.k;
    let best: Hit | null = null;
    let near = (8 / v.k) ** 2;
    for (const site of sites) {
      const d = (site.px - wx) ** 2 + (site.py - wy) ** 2;
      if (d < near && shown(site.band)) [near, best] = [d, { kind: "site", site }];
    }
    if (best) return best;
    const label = named.current.find((n) => shown(n.site.band) && x >= n.span[0] && x <= n.span[2] && y >= n.span[1] && y <= n.span[3]);
    if (label) return { kind: "site", site: label.site };
    const reach = 5 / v.k;
    near = reach ** 2;
    for (const line of lines) {
      if (!shown(line.band) || wx < line.box[0] - reach || wx > line.box[2] + reach || wy < line.box[1] - reach || wy > line.box[3] + reach) continue;
      const p = line.xy;
      for (let i = 0; i + 3 < p.length; i += 2) {
        const [ax, ay, bx, by] = [p[i], p[i + 1], p[i + 2], p[i + 3]];
        const len = (bx - ax) ** 2 + (by - ay) ** 2;
        const t = len === 0 ? 0 : Math.max(0, Math.min(1, ((wx - ax) * (bx - ax) + (wy - ay) * (by - ay)) / len));
        const d = (ax + t * (bx - ax) - wx) ** 2 + (ay + t * (by - ay) - wy) ** 2;
        if (d < near) [near, best] = [d, { kind: "line", line }];
      }
    }
    return best;
  });

  const place = (e: { clientX: number; clientY: number }) => {
    const r = canvas.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const resOf = (hit: Hit) => (hit.kind === "site" ? hit.site.res : hit.line.res);

  /** Ends a drag that is still going on when the map goes away. */
  const dropDrag = useRef<(() => void) | null>(null);
  useEffect(() => {
    const el = box.current!;
    const measure = () => {
      size.current = { w: Math.max(1, el.clientWidth), h: Math.max(1, el.clientHeight) };
      redraw();
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    const dark = window.matchMedia("(prefers-color-scheme: dark)");
    dark.addEventListener("change", redraw);
    // Listened to directly: the page must not scroll or zoom with the map, and React's wheel listener cannot prevent that.
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      // A pinch on a trackpad arrives as a wheel event with the control key set and small steps.
      zoom(Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0015)), place(e));
    };
    const target = canvas.current!;
    target.addEventListener("wheel", wheel, { passive: false });
    return () => {
      ro.disconnect();
      dark.removeEventListener("change", redraw);
      target.removeEventListener("wheel", wheel);
      cancelAnimationFrame(frame.current);
      dropDrag.current?.();
    };
  }, []);

  // A new model starts with everything in view; a model without real coordinates gets no world behind it.
  useEffect(() => {
    setPicked(null);
    setHover(null);
    fit();
    background.current = null;
    if (!geo.geographic) return redraw();
    let live = true;
    loadOutline().then((world) => {
      if (!live) return;
      background.current = world;
      redraw();
    });
    return () => {
      live = false;
    };
  }, [geo]);

  useEffect(() => {
    const res = props.focus;
    if (res == null) return;
    const site = sites.find((s) => s.res === res);
    const line = site ? undefined : lines.find((l) => l.res === res);
    if (!site && !line) return;
    setPicked(site ? { kind: "site", site } : { kind: "line", line: line! });
    const { w, h } = size.current;
    if (site) {
      // Close enough to tell the station from its neighbours: about 60 km across the pane.
      const near = geo.geographic ? Math.min(w, h) / 0.0015 : view.current.k * 4;
      setView({ cx: site.px, cy: site.py, k: Math.max(view.current.k, near) });
    } else {
      const b = line!.box;
      setView({ cx: (b[0] + b[2]) / 2, cy: (b[1] + b[3]) / 2, k: Math.min((w - 160) / Math.max(b[2] - b[0], 1e-9), (h - 160) / Math.max(b[3] - b[1], 1e-9)) });
    }
  }, [props.focus, geo]);

  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const start = { x: e.clientX, y: e.clientY, ...view.current };
    let moved = false;
    const move = (m: PointerEvent) => {
      const dx = m.clientX - start.x;
      const dy = m.clientY - start.y;
      if (!moved && dx * dx + dy * dy < 16) return;
      moved = true;
      setHover(null);
      setView({ cx: start.cx - dx / start.k, cy: start.cy - dy / start.k, k: view.current.k });
    };
    const drop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      dropDrag.current = null;
    };
    const up = (u: PointerEvent) => {
      drop();
      if (!moved) setPicked(hitAt(place(u).x, place(u).y));
    };
    dropDrag.current?.();
    dropDrag.current = drop;
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const describe = (hit: Hit) => {
    const o = hit.kind === "site" ? hit.site : hit.line;
    const kv = o.kv > 0 ? `${Number(o.kv.toPrecision(6))} kV` : "";
    return { name: o.name, tag: [o.class, kv].filter(Boolean).join(" · ") };
  };
  const coordinates = (site: Site) =>
    geo.geographic
      ? `${Math.abs(site.y).toFixed(5)}° ${site.y < 0 ? "S" : "N"}, ${Math.abs(site.x).toFixed(5)}° ${site.x < 0 ? "W" : "E"}`
      : `${site.x}, ${site.y}`;
  const crs = geo.crs.map((c) => c.replace(/^urn:ogc:def:crs:/, "").replace("::", ":")).join(", ");
  const sitesAre = useMemo(() => (sites.every((s) => s.class === "Substation") ? "substations" : "places"), [sites]);
  const unrouted = useMemo(() => lines.some((l) => !l.routed), [lines]);
  const approximate = useMemo(() => lines.some((l) => l.approx), [lines]);

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-baseline gap-3 px-[18px] pt-3 pb-2.5">
        <h2 className="m-0 text-lg font-semibold">Map</h2>
        <span className="text-muted-foreground">
          {sites.length.toLocaleString()}
          {sitesAre === "substations" && geo.substations > sites.length && <> of {geo.substations.toLocaleString()}</>} {sitesAre} · {lines.length.toLocaleString()} lines
          {geo.segments_unplaced > 0 && (
            <>
              {" "}
              · <span title="Line segments with an end that has no location and does not lie between two that have one">{geo.segments_unplaced.toLocaleString()} line segments without a place</span>
            </>
          )}
          {crs && <> · {crs}</>}
        </span>
        <span className="flex-1" />
        <span className="flex items-center gap-1.5 self-center">
          <Hint text="Zoom in">
            <Button variant="ghost" size="icon-sm" onClick={() => zoom(1.6)}>
              <Plus />
            </Button>
          </Hint>
          <Hint text="Zoom out">
            <Button variant="ghost" size="icon-sm" onClick={() => zoom(1 / 1.6)}>
              <Minus />
            </Button>
          </Hint>
          <Hint text="Show everything that has a location">
            <Button variant="outline" size="sm" onClick={fit}>
              Fit
            </Button>
          </Hint>
        </span>
      </header>
      <div className="relative min-h-0 flex-1 overflow-hidden border-t bg-map-sea" ref={box}>
        <canvas
          ref={canvas}
          className={cn("absolute inset-0 size-full touch-none", hover ? "cursor-pointer" : "cursor-grab")}
          onPointerDown={down}
          onPointerMove={(e) => {
            if (e.buttons) return;
            const at = place(e);
            setHover(hitAt(at.x, at.y), at);
          }}
          onPointerLeave={() => setHover(null)}
          onDoubleClick={(e) => {
            const hit = hitAt(place(e).x, place(e).y);
            if (hit) props.onSelect(resOf(hit));
            else zoom(2, place(e));
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            const hit = hitAt(place(e).x, place(e).y);
            if (!hit) return;
            setPicked(hit);
            props.onMenu?.(resOf(hit), describe(hit).name, hit.kind === "site" ? hit.site.class : hit.line.class);
          }}
        />
        {hover && (
          <div ref={tip} className={cn(FLOAT, "pointer-events-none flex max-w-[420px] flex-col overflow-hidden px-2 py-1 whitespace-nowrap")}>
            <b className="truncate">{describe(hover).name}</b>
            <span className="truncate text-muted-foreground">{describe(hover).tag}</span>
          </div>
        )}
        <div className={cn(FLOAT, "top-2.5 right-2.5 flex max-w-[220px] flex-col gap-[3px] px-2.5 py-2")}>
          {BANDS.map(
            (band, i) =>
              counts[i].sites + counts[i].lines > 0 && (
                <Label key={band.id} className="cursor-pointer gap-1.5 leading-[1.4] font-normal" title={`${counts[i].sites.toLocaleString()} places, ${counts[i].lines.toLocaleString()} lines`}>
                  <Checkbox className="size-3.5" checked={shown(i)} onCheckedChange={(on) => setHidden((h) => ({ ...h, [band.id]: on !== true }))} />
                  <span className="h-1 w-3.5 flex-none rounded-sm" style={{ background: band.color }} />
                  {band.label}
                </Label>
              ),
          )}
          {unrouted && (
            <p className="mt-1 mb-0 text-xs text-muted-foreground">
              Lines without a route of their own run straight between their ends
              {approximate && <>; dashed where an end was placed between its neighbours</>}.
            </p>
          )}
        </div>
        {picked && (
          <div className={cn(FLOAT, "bottom-2.5 left-2.5 flex max-w-[340px] flex-col gap-0.5 px-2.5 py-2")}>
            <b className="select-text">{describe(picked).name}</b>
            <span className="text-muted-foreground">{describe(picked).tag}</span>
            {picked.kind === "site" && <span className="text-muted-foreground select-text">{coordinates(picked.site)}</span>}
            {picked.kind === "line" && (
              <span className="text-muted-foreground">{picked.line.routed ? `Route of ${picked.line.pts.length / 2} points` : picked.line.approx ? "Straight link, one end placed between its neighbours" : "Straight link between the ends"}</span>
            )}
            <span className="mt-1.5 flex gap-1.5">
              <Button variant="outline" size="sm" onClick={() => props.onSelect(resOf(picked))}>
                Show object
              </Button>
              <Button variant="outline" size="sm" onClick={() => setPicked(null)}>
                Clear
              </Button>
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

export default memo(GeoMap);
