import { useMemo, useState, type PointerEvent as ReactPointerEvent } from "react";
import { cn } from "@/lib/utils";

export type PointCol = { name: string; iri: string; unit: string };
export type PointRow = { res: number; values: (number | null)[] };
export type PointsData = {
  class: string;
  axis: number | null;
  stepped: boolean;
  columns: PointCol[];
  rows: PointRow[];
  total: number;
};

/** One plot: columns that share a unit, drawn against the axis column. */
type Group = { unit: string; cols: number[] };

const W = 420;
const H = 194;
const PLOT = { left: 52, right: 14, top: 10, bottom: 20 };
/** Series per plot; the colours are a fixed order and are not cycled. */
const SERIES = 4;
/** Up to here every point gets a marker; beyond that only the hovered one. */
const MARKED = 30;

/** The colours of the series, in their order: as a line, as a marker and as the swatch of a key. */
const STROKE = ["stroke-series-1", "stroke-series-2", "stroke-series-3", "stroke-series-4"];
const FILL = ["fill-series-1", "fill-series-2", "fill-series-3", "fill-series-4"];
const BG = ["bg-series-1", "bg-series-2", "bg-series-3", "bg-series-4"];
const SWATCH = "mr-[5px] inline-block h-[3px] w-2.5 rounded-[1px] align-middle";
const TICK = "fill-muted-foreground text-xs tabular-nums";
const DOT = "stroke-background stroke-2";

const fmt = (v: number) => (Object.is(v, -0) ? "0" : Number(v.toPrecision(6)).toString());

/** A round distance that splits `lo..hi` into about `about` parts. */
function roundStep(lo: number, hi: number, about: number): number {
  const raw = (hi - lo) / about;
  const mag = 10 ** Math.floor(Math.log10(raw));
  return [1, 2, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? raw;
}

/** Round positions within `lo..hi`. */
function ticks(lo: number, hi: number, about: number): number[] {
  const step = roundStep(lo, hi, about);
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 1e-9; v += step) out.push(Number(v.toPrecision(12)));
  return out;
}

const plotW = W - PLOT.left - PLOT.right;
const plotH = H - PLOT.top - PLOT.bottom;

/** The points of a table or curve: drawn against the column the others depend on, and listed. */
export default function Points(props: {
  points: PointsData;
  /** A standard is loaded: the head of a column leads to what it says about it. */
  linked: boolean;
  onSelect: (res: number) => void;
  onDefine: (iri: string) => void;
}) {
  const [hover, setHover] = useState<number | null>(null);
  const p = props.points;

  const spans = useMemo(
    () =>
      p.columns.map((_, c) => {
        const vs = p.rows.map((r) => r.values[c]).filter((v): v is number => v != null);
        return { min: Math.min(...vs), max: Math.max(...vs), count: vs.length };
      }),
    [p],
  );
  const varying = (c: number) => spans[c].count > 1 && spans[c].max > spans[c].min;
  const plottable = p.axis != null && varying(p.axis);
  /** A table's column that never changes (b and g at zero) says nothing as a line; a curve's flat limit is the curve. */
  const drawn = (c: number) => (p.class === "CurveData" ? spans[c].count > 0 : varying(c));

  /** Columns with the same stated unit share a plot; a column without one stands alone. */
  const groups = useMemo<Group[]>(() => {
    if (!plottable) return [];
    const out: Group[] = [];
    p.columns.forEach((col, c) => {
      if (c === p.axis || !drawn(c)) return;
      const home = col.unit ? out.find((g) => g.unit === col.unit && g.cols.length < SERIES) : undefined;
      if (home) home.cols.push(c);
      else out.push({ unit: col.unit, cols: [c] });
    });
    return out;
    // `plottable` and `drawn` follow from `p` and `spans`.
  }, [p, spans]);
  const flat = p.columns.map((col, c) => ({ col, c })).filter(({ c }) => c !== p.axis && spans[c].count > 0 && !drawn(c));

  const axisSpan = spans[p.axis ?? 0];
  const xScale = (v: number) => PLOT.left + ((v - axisSpan.min) / (axisSpan.max - axisSpan.min)) * plotW;
  const xTicks = useMemo(() => (plottable ? ticks(axisSpan.min, axisSpan.max, 6) : []), [plottable, axisSpan]);

  const plot = (g: Group, at: number) => {
    const axis = p.axis!;
    let lo = Math.min(...g.cols.map((c) => spans[c].min));
    let hi = Math.max(...g.cols.map((c) => spans[c].max));
    if (lo === hi) [lo, hi] = [lo - (Math.abs(lo) || 1) * 0.5, hi + (Math.abs(hi) || 1) * 0.5];
    // The value axis runs between round numbers that enclose the data.
    const step = roundStep(lo, hi, 4);
    const bottom = Math.floor(lo / step + 1e-9) * step;
    const top = Math.ceil(hi / step - 1e-9) * step;
    const all = ticks(bottom, top, Math.round((top - bottom) / step));
    const y = (v: number) => PLOT.top + (1 - (v - bottom) / (top - bottom)) * plotH;
    const x = (row: PointRow) => xScale(row.values[axis]!);
    const path = (c: number) => {
      let d = "";
      for (const row of p.rows) {
        if (row.values[c] == null || row.values[axis] == null) continue;
        const [px, py] = [x(row).toFixed(1), y(row.values[c]!).toFixed(1)];
        d += d === "" ? `M${px} ${py}` : p.stepped ? `H${px}V${py}` : `L${px} ${py}`;
      }
      return d;
    };
    const nearest = (e: ReactPointerEvent<SVGSVGElement>) => {
      const box = e.currentTarget.getBoundingClientRect();
      const where = ((e.clientX - box.left) / box.width) * W;
      let best: number | null = null;
      p.rows.forEach((row, i) => {
        if (row.values[axis] == null) return;
        if (best == null || Math.abs(x(row) - where) < Math.abs(x(p.rows[best]) - where)) best = i;
      });
      setHover(best);
    };
    // A row hovered in a table that has since become shorter is no row.
    const hot = hover == null ? null : (p.rows[hover] ?? null);
    const hotX = hot && hot.values[axis] != null ? x(hot) : null;

    return (
      <figure key={at} className="m-0 w-[420px] max-w-full">
        <figcaption className="flex flex-wrap gap-x-3 gap-y-0.5 pl-[52px] text-xs">
          {g.cols.map((c, i) => (
            <span key={c}>
              <i className={cn(SWATCH, BG[i])} />
              {p.columns[c].name}
            </span>
          ))}
          <span className="text-muted-foreground">
            {g.unit ? `${g.unit}, ` : ""}against {p.columns[axis].name}
            {p.columns[axis].unit ? ` (${p.columns[axis].unit})` : ""}
          </span>
        </figcaption>
        <div className="relative">
          <svg className="block h-auto w-full select-none" viewBox={`0 0 ${W} ${H}`} onPointerMove={nearest} onPointerLeave={() => setHover(null)}>
            {all.map((v) => (
              <g key={v}>
                <line className="stroke-border stroke-1" x1={PLOT.left} x2={W - PLOT.right} y1={y(v)} y2={y(v)} />
                <text className={TICK} x={PLOT.left - 6} y={y(v)} textAnchor="end" dominantBaseline="middle">
                  {fmt(v)}
                </text>
              </g>
            ))}
            {xTicks.map((v) => (
              <text key={v} className={TICK} x={xScale(v)} y={H - PLOT.bottom + 14} textAnchor="middle">
                {fmt(v)}
              </text>
            ))}
            {hotX != null && <line className="stroke-muted-foreground stroke-1" x1={hotX} x2={hotX} y1={PLOT.top} y2={H - PLOT.bottom} />}
            {g.cols.map((c, i) => (
              <g key={c}>
                <path className={cn("fill-none stroke-2 [stroke-linecap:round] [stroke-linejoin:round]", STROKE[i])} d={path(c)} />
                {p.rows.length <= MARKED && p.rows.map((row, r) => (row.values[c] != null && row.values[axis] != null ? <circle key={r} className={cn(DOT, FILL[i])} cx={x(row)} cy={y(row.values[c]!)} r="4" /> : null))}
                {hotX != null && hot!.values[c] != null && <circle className={cn(DOT, FILL[i])} cx={hotX} cy={y(hot!.values[c]!)} r="4.5" />}
              </g>
            ))}
          </svg>
          {hotX != null && (
            <div
              className={cn("pointer-events-none absolute top-1.5 rounded border bg-muted px-2 py-1 text-xs whitespace-nowrap tabular-nums", hotX > W / 2 ? "-ml-2.5 -translate-x-full" : "ml-2.5")}
              style={{ left: `${(hotX / W) * 100}%` }}
            >
              <div className="text-muted-foreground">
                {p.columns[axis].name} {fmt(hot!.values[axis]!)}
              </div>
              {g.cols.map((c, i) => (
                <div key={c}>
                  <i className={cn(SWATCH, BG[i])} />
                  {p.columns[c].name} <b>{hot!.values[c] == null ? "not set" : fmt(hot!.values[c]!)}</b>
                </div>
              ))}
            </div>
          )}
        </div>
      </figure>
    );
  };

  return (
    <>
      <h3 className="mt-5 mb-1 font-semibold">
        Points
        <span className="text-muted-foreground">
          {" "}
          · {p.total} {p.class}
          {p.total > p.rows.length && <>, the first {p.rows.length} shown</>}
        </span>
      </h3>
      {groups.length > 0 && <div className="mt-2 mb-1 flex flex-wrap gap-x-7 gap-y-3">{groups.map(plot)}</div>}
      {plottable && flat.length > 0 && <p className="mt-0 mb-2 text-xs text-muted-foreground">Not drawn, the same at every point: {flat.map(({ col, c }) => `${col.name} ${fmt(spans[c].min)}`).join(", ")}</p>}
      <table className="mt-1.5 w-auto border-collapse">
        <thead>
          <tr>
            {p.columns.map((col, c) => (
              <th
                key={c}
                className={cn("py-0.5 pr-[22px] pl-0 text-right align-top text-xs font-normal whitespace-nowrap text-muted-foreground", props.linked && "cursor-pointer hover:text-primary")}
                title={col.iri}
                onClick={() => props.linked && props.onDefine(col.iri)}
              >
                {col.name}
                {col.unit && <span className="text-muted-foreground"> {col.unit}</span>}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {p.rows.map((row, i) => (
            <tr key={i} className={cn("cursor-pointer", hover === i && "*:bg-accent")} title="Open this point" onClick={() => props.onSelect(row.res)} onPointerEnter={() => setHover(i)} onPointerLeave={() => setHover(null)}>
              {row.values.map((v, c) => (
                <td key={c} className="border-t py-0.5 pr-[22px] pl-0 text-right align-top font-mono text-[12px] tabular-nums">
                  {v == null ? "" : fmt(v)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
