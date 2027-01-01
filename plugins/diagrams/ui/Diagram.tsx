import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Hint } from "@/components/hint";
import { Button } from "@/components/ui/button";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { useEvent } from "@/lib/hooks";
import { cn } from "@/lib/utils";
import { extent, placeLabels, type Placed } from "./labels";

export type DiagramInfo = { res: number; name: string; objects: number };
type Shape = { res: number | null; label: string; class: string; points: [number, number][]; rotation: number; polygon: boolean; text: string | null; open: boolean | null; focus: boolean; minor: boolean };
export type DiagramData = { res: number; name: string; bounds: [number, number, number, number]; y_down: boolean; shapes: Shape[] };
type Box = { x: number; y: number; w: number; h: number };

const SWITCHES = ["Breaker", "Disconnector", "LoadBreakSwitch", "Switch", "GroundDisconnector"];
const SOURCES = ["SynchronousMachine", "AsynchronousMachine", "ExternalNetworkInjection", "EquivalentInjection", "EnergySource", "GeneratingUnit"];
const LOADS = ["EnergyConsumer", "ConformLoad", "NonConformLoad", "StationSupply"];
const NODES = ["ConnectivityNode", "TopologicalNode", "BusbarSection"];

/** What a diagram is drawn with: light or dark as the app is, and always light in a file. */
const STYLE = (ink: string, dim: string, paper: string, accent: string) => `
.dg-line{fill:none;stroke:${ink};stroke-width:.18;vector-effect:none;stroke-linejoin:round;stroke-linecap:round}
.dg-bus{stroke-width:.55}
.dg-link{stroke:${dim};stroke-width:.12}
.dg-sym{fill:${paper};stroke:${ink};stroke-width:.16}
.dg-closed{fill:${ink}}
.dg-dot{fill:${ink};stroke:none}
.dg-text{fill:${dim};font:1.1px -apple-system,"Segoe UI",sans-serif;stroke:none}
.dg-focus .dg-line,.dg-focus.dg-line,.dg-focus .dg-sym{stroke:${accent}}
.dg-focus .dg-closed,.dg-focus .dg-dot{fill:${accent}}
`;
/** In the window the colours are the theme's, so they follow it; what can be clicked lights up under the pointer. */
const LIVE = `${STYLE("var(--foreground)", "var(--muted-foreground)", "var(--background)", "var(--primary)")}.dg-hit:hover .dg-line,.dg-hit:hover .dg-sym{stroke:var(--primary)}
`;

const fyOf = (data: DiagramData) => (y: number) => (data.y_down ? y : -y);

/** The drawing itself. It is rendered once per diagram: moving, zooming and pointing leave it alone. */
const Shapes = memo(function Shapes(props: { data: DiagramData; unit: number; names: (Placed | null)[] }) {
  const u = props.unit;
  const fy = fyOf(props.data);
  const path = (s: Shape) => s.points.map((p, i) => `${i ? "L" : "M"}${p[0]} ${fy(p[1])}`).join("") + (s.polygon ? "Z" : "");
  const names = props.names;
  return (
    <g style={{ "--u": u } as CSSProperties}>
      {props.data.shapes.map((s, i) => {
        const group = cn(s.focus && "dg-focus", s.res != null && "dg-hit") || undefined;
        if (s.points.length > 1) {
          const kind = NODES.includes(s.class) ? "dg-line dg-bus" : s.class === "Terminal" ? "dg-line dg-link" : "dg-line";
          return (
            <g key={i} data-i={i} className={group}>
              <title>{s.label + (s.class ? ` · ${s.class}` : "")}</title>
              <path className={kind} d={path(s)} style={{ strokeWidth: `${(kind.includes("bus") ? 0.3 : kind.includes("link") ? 0.07 : 0.1) * u}` }} />
            </g>
          );
        }
        const [x, y] = [s.points[0][0], fy(s.points[0][1])];
        const sw = { strokeWidth: `${0.09 * u}` };
        const closed = s.open === false;
        const symbol = () => {
          if (s.text != null && s.res == null) return null;
          if (s.class === "Breaker") return <rect className={closed ? "dg-sym dg-closed" : "dg-sym"} x={-0.45 * u} y={-0.45 * u} width={0.9 * u} height={0.9 * u} style={sw} />;
          if (SWITCHES.includes(s.class)) return <circle className={closed ? "dg-sym dg-closed" : "dg-sym"} r={0.32 * u} style={sw} />;
          if (s.class === "PowerTransformer")
            return (
              <>
                <circle className="dg-sym" cy={-0.3 * u} r={0.42 * u} style={{ ...sw, fill: "none" }} />
                <circle className="dg-sym" cy={0.3 * u} r={0.42 * u} style={{ ...sw, fill: "none" }} />
              </>
            );
          if (SOURCES.includes(s.class))
            return (
              <>
                <circle className="dg-sym" r={0.5 * u} style={sw} />
                <path className="dg-line" d={`M${-0.28 * u} 0q${0.14 * u} ${-0.3 * u} ${0.28 * u} 0t${0.28 * u} 0`} style={sw} />
              </>
            );
          if (LOADS.includes(s.class)) return <path className="dg-sym dg-closed" d={`M${-0.4 * u} ${-0.3 * u}h${0.8 * u}l${-0.4 * u} ${0.7 * u}z`} style={sw} />;
          if (s.class.includes("ShuntCompensator") || s.class === "SeriesCompensator")
            return <path className="dg-line" d={`M${-0.4 * u} ${-0.12 * u}h${0.8 * u}M${-0.4 * u} ${0.12 * u}h${0.8 * u}`} style={{ strokeWidth: `${0.12 * u}` }} />;
          if (NODES.includes(s.class)) return <circle className="dg-dot" r={0.16 * u} />;
          // A control of a machine is no part of the network: a mark that it is there, named on pointing.
          if (s.minor) return <circle className="dg-sym" r={0.13 * u} style={{ strokeWidth: `${0.06 * u}` }} />;
          return <circle className="dg-sym" r={0.28 * u} style={sw} />;
        };
        return (
          <g key={i} data-i={i} className={group} transform={`translate(${x} ${y})${s.rotation ? ` rotate(${s.rotation})` : ""}`}>
            <title>{s.label + (s.class ? ` · ${s.class}` : "")}</title>
            {symbol()}
          </g>
        );
      })}
      {/* The names last, over everything; they take no clicks, what they name does. */}
      <g style={{ pointerEvents: "none" }}>
        {props.data.shapes.map((s, i) => {
          const at = names[i];
          return at ? (
            <text key={i} className={cn("dg-text", s.focus && "dg-focus-text")} x={at.x} y={at.y} textAnchor={at.anchor} style={{ fontSize: `${at.size}px` }}>
              {s.text ?? s.label}
            </text>
          ) : null;
        })}
      </g>
    </g>
  );
});

/**
 * A diagram of the model's diagram layout, as a schematic: lines and busbars
 * as they are laid out, a symbol per kind of equipment at its point. The
 * wheel zooms, dragging moves, a click shows the object.
 */
function Diagram(props: {
  data: DiagramData;
  all: DiagramInfo[];
  onPick: (diagram: number) => void;
  onSelect: (res: number) => void;
  onMenu?: (res: number, label: string, tag: string) => void;
  /** Ask where to keep a file called `name` and write there what `text` gives. */
  onSave: (name: string, text: () => string | null) => Promise<void>;
}) {
  const svg = useRef<SVGSVGElement>(null);
  const d = props.data;
  /** y as the screen has it. */
  const fy = fyOf(d);
  const full = useMemo<Box>(() => {
    const [x0, y0, x1, y1] = d.bounds;
    const [top, bottom] = d.y_down ? [y0, y1] : [-y1, -y0];
    const pad = Math.max(x1 - x0, bottom - top, 1) * 0.03;
    return { x: x0 - pad, y: top - pad, w: x1 - x0 + 2 * pad, h: bottom - top + 2 * pad };
  }, [d]);
  /** The size of a symbol: a fraction of the room each shape has on average. */
  const unit = useMemo(() => {
    const single = d.shapes.filter((s) => s.points.length === 1);
    if (single.length < 2) return Math.max(full.w, full.h) / 60;
    // Half the typical distance between neighbouring symbols, from a sample.
    const sample = single.slice(0, 400);
    const nearest = sample.map((a) => {
      let best = Infinity;
      for (const b of single) {
        if (a === b) continue;
        const dist = Math.hypot(a.points[0][0] - b.points[0][0], a.points[0][1] - b.points[0][1]);
        if (dist > 0 && dist < best) best = dist;
      }
      return best;
    });
    nearest.sort((a, b) => a - b);
    const median = nearest[Math.floor(nearest.length / 2)];
    return Number.isFinite(median) ? median * 0.45 : Math.max(full.w, full.h) / 60;
  }, [d, full]);
  /** Where each name goes: the layout places symbols and lines, the names are put where there is room. */
  const names = useMemo(
    () =>
      placeLabels(
        d.shapes.map((s) => ({ ...s, points: s.points.map((p) => [p[0], fyOf(d)(p[1])] as [number, number]), node: NODES.includes(s.class) })),
        unit,
      ),
    [d, unit],
  );
  /** The whole drawing with its names, which reach past the outermost symbols. */
  const frame = useMemo<Box>(() => {
    let [x0, y0, x1, y1] = [full.x, full.y, full.x + full.w, full.y + full.h];
    names.forEach((at, i) => {
      if (!at) return;
      const r = extent(at, d.shapes[i].text ?? d.shapes[i].label);
      [x0, y0, x1, y1] = [Math.min(x0, r[0] - unit), Math.min(y0, r[1] - unit), Math.max(x1, r[2] + unit), Math.max(y1, r[3] + unit)];
    });
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  }, [full, names, d, unit]);
  /** What of the diagram the window shows. It changes with every step of a drag, so it is written to the drawing directly. */
  const box = useRef<Box>({ x: 0, y: 0, w: 1, h: 1 });
  const setBox = (b: Box) => {
    box.current = b;
    svg.current?.setAttribute("viewBox", `${b.x} ${b.y} ${b.w} ${b.h}`);
  };

  const fit = () => {
    const focus = d.shapes.filter((s) => s.focus).flatMap((s) => s.points);
    if (focus.length === 0) return setBox(frame);
    const xs = focus.map((p) => p[0]);
    const ys = focus.map((p) => fy(p[1]));
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
    // A single switch is shown with its bay around it, not filling the window.
    const w = Math.max((x1 - x0) * 1.5, unit * 40);
    const h = Math.max((y1 - y0) * 1.5, unit * 40);
    setBox({ x: (x0 + x1 - w) / 2, y: (y0 + y1 - h) / 2, w, h });
  };
  useLayoutEffect(fit, [d]);

  /** A point of the window in the diagram's coordinates. */
  const at = (e: { clientX: number; clientY: number }) => {
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.current!.getScreenCTM()!.inverse());
    return [p.x, p.y] as const;
  };
  const wheel = useEvent((e: WheelEvent) => {
    e.preventDefault();
    const [x, y] = at(e);
    const k = Math.exp(Math.max(-1, Math.min(1, e.deltaY / 240)));
    const b = box.current;
    const w = Math.min(Math.max(b.w * k, unit * 4), full.w * 4);
    const scale = w / b.w;
    setBox({ x: x - (x - b.x) * scale, y: y - (y - b.y) * scale, w, h: b.h * scale });
  });
  // Listened to directly: the wheel must not scroll the page, and React's wheel listener cannot prevent that.
  useEffect(() => {
    const el = svg.current!;
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [wheel]);

  // The pointer is captured while it is down, so what was pressed has to be noted then.
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  /** Whether the press that just ended moved the diagram; a click that follows it selects nothing. */
  const dragged = useRef(false);
  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    drag.current = { x: e.clientX, y: e.clientY, moved: false };
    svg.current!.setPointerCapture(e.pointerId);
  };
  /** What a click would show, named in the bar: the names in the drawing are small until zoomed in. */
  const [hover, setHover] = useState<Shape>();
  const move = (e: React.PointerEvent) => {
    const held = drag.current;
    if (!held) return setHover(shapeAt(e));
    const el = svg.current!;
    const b = box.current;
    const scale = Math.max(b.w / el.clientWidth, b.h / el.clientHeight);
    if (Math.abs(e.clientX - held.x) + Math.abs(e.clientY - held.y) > 3) held.moved = true;
    setBox({ ...b, x: b.x - (e.clientX - held.x) * scale, y: b.y - (e.clientY - held.y) * scale });
    held.x = e.clientX;
    held.y = e.clientY;
  };
  const up = (e: React.PointerEvent) => {
    const was = drag.current;
    drag.current = null;
    svg.current!.releasePointerCapture(e.pointerId);
    dragged.current = !!was?.moved;
  };
  const click = (e: React.MouseEvent) => {
    const shape = dragged.current ? undefined : shapeAt(e);
    dragged.current = false;
    if (shape?.res != null) props.onSelect(shape.res);
  };
  /**
   * The shape of an object at the pointer, or the nearest within a few
   * pixels: lines are thin and symbols small, so an exact hit is too much to ask.
   */
  const shapeAt = (e: { clientX: number; clientY: number }) => {
    const [x, y] = at(e);
    const el = svg.current!;
    const reach = 7 * Math.max(box.current.w / Math.max(el.clientWidth, 1), box.current.h / Math.max(el.clientHeight, 1));
    const u = unit;
    let best: Shape | undefined;
    let least = Infinity;
    for (const s of d.shapes) {
      if (s.res == null) continue;
      let dist = Infinity;
      if (s.points.length === 1) {
        // A symbol reaches half a unit; a hit on it beats any line under it.
        dist = Math.max(0, Math.hypot(x - s.points[0][0], y - fy(s.points[0][1])) - 0.5 * u) - reach;
      } else {
        for (let i = 1; i < s.points.length; i++) {
          const [ax, ay, bx, by] = [s.points[i - 1][0], fy(s.points[i - 1][1]), s.points[i][0], fy(s.points[i][1])];
          const len = (bx - ax) ** 2 + (by - ay) ** 2;
          const t = len === 0 ? 0 : Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len));
          dist = Math.min(dist, Math.hypot(x - ax - t * (bx - ax), y - ay - t * (by - ay)));
        }
      }
      if (dist < least) [least, best] = [dist, s];
    }
    return least <= reach ? best : undefined;
  };

  const exportSvg = () => {
    // What is saved is the diagram on show when the button was pressed, whatever comes after.
    const f = frame;
    return props.onSave(`${d.name.replace(/[\\/:]/g, "_")}.svg`, () => {
      if (!svg.current) return null;
      const copy = svg.current.cloneNode(true) as SVGSVGElement;
      copy.setAttribute("xmlns", "http://www.w3.org/2000/svg");
      copy.setAttribute("viewBox", `${f.x} ${f.y} ${f.w} ${f.h}`);
      copy.setAttribute("width", String(Math.round(f.w * 4)));
      copy.setAttribute("height", String(Math.round(f.h * 4)));
      copy.removeAttribute("class");
      copy.querySelectorAll(".dg-focus").forEach((el) => el.classList.remove("dg-focus"));
      copy.querySelector("style")!.textContent = STYLE("#111", "#555", "#fff", "#111");
      const paper = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      for (const [k, v] of Object.entries({ x: f.x, y: f.y, width: f.w, height: f.h, fill: "#fff" })) paper.setAttribute(k, String(v));
      copy.insertBefore(paper, copy.querySelector("style")!.nextSibling);
      return `<?xml version="1.0" encoding="UTF-8"?>\n${new XMLSerializer().serializeToString(copy)}\n`;
    });
  };

  const drawn = useMemo(() => d.shapes.filter((s) => s.res != null).length, [d]);
  const highlighted = useMemo(() => d.shapes.filter((s) => s.focus).length, [d]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2.5 border-b px-3.5 py-2">
        <Hint text="The diagrams of this model">
          <NativeSelect size="sm" className="max-w-[280px]" value={d.res} onChange={(e) => props.onPick(Number(e.currentTarget.value))}>
            {props.all.map((a) => (
              <NativeSelectOption key={a.res} value={a.res}>
                {a.name}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </Hint>
        <span className="flex-none text-muted-foreground">
          {drawn.toLocaleString()} objects
          {highlighted > 0 && <> · {highlighted.toLocaleString()} highlighted</>}
        </span>
        {hover && (
          <span className="overflow-hidden font-semibold text-ellipsis whitespace-nowrap">
            {hover.label} <span className="font-normal text-muted-foreground">{hover.class}</span>
          </span>
        )}
        <span className="flex-1" />
        <Hint text="Show the whole diagram">
          <Button variant="outline" size="sm" onClick={() => setBox(frame)}>
            Fit
          </Button>
        </Hint>
        <Hint text="The whole diagram as an SVG file, black on white">
          <Button variant="outline" size="sm" onClick={exportSvg}>
            Export SVG…
          </Button>
        </Hint>
      </div>
      <svg
        ref={svg}
        className={cn("min-h-0 w-full flex-1 touch-none select-none", hover ? "cursor-pointer" : "cursor-grab active:cursor-grabbing")}
        onPointerLeave={() => setHover(undefined)}
        preserveAspectRatio="xMidYMid meet"
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onClick={click}
        onContextMenu={(e) => {
          const s = shapeAt(e);
          if (s?.res != null && props.onMenu) (e.preventDefault(), props.onMenu(s.res, s.label, s.class));
        }}
      >
        <style>{LIVE}</style>
        <Shapes data={d} unit={unit} names={names} />
      </svg>
    </div>
  );
}

export default memo(Diagram);
