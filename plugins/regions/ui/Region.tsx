import { useEffect, useState } from "react";
import Dialog, { DialogError } from "@/Dialog";
import type { Host } from "@/Plugins";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Hint } from "@/components/hint";
import { item } from "@/components/bits";
import { useLatest, useResource } from "@/lib/hooks";
import { cn } from "@/lib/utils";

type Region = { res: number; name: string; kind: string; parent: number | null; substations: number };
type Counts = { objects: number; substations: number; ties: number; dangling: number };

/**
 * A part of the model as a model of its own: one region, or every region in
 * a folder each. Equipment that connects a region with what lies outside is
 * left out, or kept with the nodes it ends on there.
 */
export default function RegionExport(props: { host: Host }) {
  const { host } = props;
  const regions = useResource(() => host.call<Region[]>("regions"), [host]);
  const [picked, setPicked] = useState<Region | null>(null);
  const [ties, setTies] = useState(false);
  const [counts, setCounts] = useState<Counts | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ text: string; bad: boolean } | null>(null);
  const [filter, setFilter] = useState("");
  /** As it stands when the folder has been chosen, which can be a while after the click. */
  const tiesNow = useLatest(ties);

  const all = regions.data ?? [];
  const q = filter.trim().toLowerCase();
  const shown = q ? all.filter((r) => r.name.toLowerCase().includes(q)) : all;
  const hasSubs = all.some((r) => r.kind === "SubGeographicalRegion" && r.substations > 0);

  useEffect(() => {
    let live = true;
    setCounts(null);
    if (picked) host.call<Counts>("preview", { res: picked.res, ties }).then((c) => live && setCounts(c));
    return () => {
      live = false;
    };
  }, [picked, ties]);

  const run = async (what: () => Promise<string>) => {
    setBusy(true);
    setNote(null);
    try {
      setNote({ text: await what(), bad: false });
    } catch (e) {
      setNote({ text: String(e), bad: true });
    } finally {
      setBusy(false);
    }
  };

  const exportOne = async () => {
    const r = picked!;
    const path = await host.place({ title: `Export ${r.name} as a folder of CIMXML files`, name: r.name.replace(/[\\/:]/g, "_") });
    if (!path) return;
    run(async () => {
      const out = await host.call<{ counts: Counts; files: [string, number][] }>("export", { res: r.res, ties: tiesNow.current, path });
      return `${out.counts.objects.toLocaleString()} objects in ${out.files.length} files written to ${path}`;
    });
  };

  const split = async (whole: boolean) => {
    const path = await host.place({ title: "Split the model: a folder for each region, in this folder", name: `by ${whole ? "region" : "subregion"}` });
    if (!path) return;
    run(async () => {
      const out = await host.call<{ regions: [string, number][] }>("split", { whole, ties: tiesNow.current, path });
      return `${out.regions.length.toLocaleString()} regions written to ${path}`;
    });
  };

  return (
    <Dialog
      title="Export region"
      className="max-h-[80vh] w-[min(640px,92vw)]"
      onClose={host.close}
      actions={
        all.length > 0 ? (
          <>
            <Hint text="Every geographical region as a model of its own, a folder each">
              <Button variant="outline" disabled={busy} onClick={() => split(true)}>
                Split by region…
              </Button>
            </Hint>
            {hasSubs ? (
              <Hint text="Every subregion as a model of its own, a folder each">
                <Button variant="outline" disabled={busy} onClick={() => split(false)}>
                  Split by subregion…
                </Button>
              </Hint>
            ) : null}
          </>
        ) : null
      }
      primary={
        <Button disabled={busy || !picked || !counts || counts.objects === 0} onClick={exportOne}>
          {busy ? "Writing…" : "Export…"}
        </Button>
      }
    >
      {all.length > 0 ? (
        <>
          <div className="flex min-h-0 flex-1 flex-col gap-2 px-3.5 pt-2.5">
            <Input type="search" className="flex-none" placeholder="Filter regions" value={filter} onChange={(e) => setFilter(e.currentTarget.value)} />
            <div className="max-h-[46vh] min-h-40 flex-1 overflow-auto rounded-md border p-1">
              {shown.map((r) => (
                <div key={r.res} className={cn(item(picked?.res === r.res), "grid grid-cols-[minmax(0,1fr)_80px_120px]")} onClick={() => setPicked(r)}>
                  <span className={cn("truncate", r.kind === "SubGeographicalRegion" && r.parent != null && "pl-4", r.substations === 0 && "text-muted-foreground")}>{r.name}</span>
                  <span className="text-muted-foreground">{r.kind === "GeographicalRegion" ? "Region" : "Subregion"}</span>
                  <span className="text-right text-muted-foreground tabular-nums">{r.substations.toLocaleString()} substations</span>
                </div>
              ))}
            </div>
          </div>
          <div className="flex flex-none flex-col gap-1 px-3.5 py-2.5">
            <Hint text="Lines and other equipment that connect the region with what lies outside. Included, they come with the nodes they end on outside and the substations those stand in.">
              <Label className="self-start py-0.5 font-normal">
                <Checkbox checked={ties} onCheckedChange={(on) => setTies(on === true)} /> Include tie-lines
              </Label>
            </Hint>
            <span className="text-muted-foreground">
              {!picked ? (
                "Choose a region to export, or split the whole model."
              ) : !counts ? (
                "Counting…"
              ) : (
                <>
                  {counts.objects.toLocaleString()} objects, {counts.substations.toLocaleString()} substations, {counts.ties.toLocaleString()} tie-lines {ties ? "included" : "left out"}
                  {counts.dangling > 0 ? <>, {counts.dangling.toLocaleString()} references to objects left out</> : null}
                </>
              )}
            </span>
          </div>
          {note?.bad ? <DialogError className="mt-0 flex-none pb-2.5">{note.text}</DialogError> : note ? <p className="m-0 flex-none px-3.5 pb-2.5 select-text [overflow-wrap:anywhere]">{note.text}</p> : null}
        </>
      ) : (
        <p className="m-0 px-3.5 py-7 text-center text-muted-foreground">{regions.loading ? "…" : "This model has no geographical regions."}</p>
      )}
    </Dialog>
  );
}
