/** The bar at the bottom, and the bar of a rule run. */

import { X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { clock, useApp } from "./state";

/** Where a rule run stands, and what the last one came to. */
export function RunBar() {
  const r = useApp((st) => st.ruleRun);
  const n = useApp((st) => st.ruleNote);
  const p = r?.progress ?? null;
  const share = p && p.of > 0 ? p.done / p.of : 0;
  return (
    <>
      {r ? (
        <div className="flex-none border-t bg-muted px-3 pt-1.5 pb-[7px] select-text" role="status">
          <div className="flex min-w-0 items-center gap-2.5">
            <b>Running rules</b>
            <span className="min-w-0 truncate">{!p ? "Reading the rule files…" : p.step}</span>
            <span className="flex-1" />
            {p ? (
              <span className="text-muted-foreground">
                file {Math.min(p.done + 1, p.of)} of {p.of} · {p.found.toLocaleString()} findings
              </span>
            ) : null}
            <span className="flex-none tabular-nums">{clock(r.seconds)}</span>
            <span className="w-9 flex-none text-right font-semibold tabular-nums">{Math.round(share * 100)}%</span>
            <Hint text="Stops after the file at work; what was found so far is kept">
              <Button variant="outline" size="sm" onClick={app.stopRules} disabled={r.stopping}>
                {r.stopping ? "Stopping…" : "Stop"}
              </Button>
            </Hint>
          </div>
          <div className="relative mt-1.5 h-1 overflow-hidden rounded-sm bg-border">
            <div className="h-full rounded-sm bg-primary transition-[width] duration-250 ease-out motion-safe:animate-pulse" style={{ width: `${Math.max(share * 100, 1.5)}%` }} />
          </div>
        </div>
      ) : null}
      {n ? (
        <div className={cn("flex-none border-t bg-muted px-3 pt-1.5 pb-[7px] select-text", n.bad && "text-destructive")}>
          <div className="flex min-w-0 items-center gap-2.5">
            <span>{n.text}</span>
            <span className="flex-1" />
            <Hint text="Dismiss">
              <Button variant="ghost" size="icon-xs" onClick={() => app.setRuleNote(null)} aria-label="Dismiss">
                <X />
              </Button>
            </Hint>
          </div>
          {n.details.map((line, i) => (
            <div key={i} className="text-xs text-muted-foreground">
              {line}
            </div>
          ))}
        </div>
      ) : null}
    </>
  );
}

const STATUS_LINK = "cursor-pointer hover:underline";

/** How much of this window AI clients of the MCP server get to see. Shown while the server runs, so that it is never a surprise. */
function Shared(props: { scopes: string[]; kept: boolean; model: boolean }) {
  const has = (scope: string) => props.scopes.includes(scope);
  const [text, tip] = has("change")
    ? ["AI clients can change this model", "Clients of the MCP server read the data of this window and change it."]
    : has("read")
      ? ["AI clients can read this model", "Clients of the MCP server read the data of this window: objects, values, query results."]
      : has("outline")
        ? ["AI clients see this model in outline", "Clients of the MCP server see which classes this model has and how many objects, and no names or values."]
        : [props.kept ? "Workspace kept from AI clients" : "AI clients: standards only", "Clients of the MCP server read the standards and work in the studio. They see nothing of the model."];
  return (
    <span className={cn(STATUS_LINK, props.model && has("read") ? "text-foreground" : undefined)} title={`${tip} Click to change.`} onClick={() => app.setSettings({ section: "mcp" })}>
      {text}
    </span>
  );
}

export function StatusBar() {
  const st = useApp();
  const { opened: o, bare, validation: v, ws, update } = st;
  return (
    <footer className="flex flex-none gap-4 overflow-hidden border-t bg-muted px-2.5 py-[3px] text-xs whitespace-nowrap text-muted-foreground">
      {o ? (
        <>
          <Popover>
            <PopoverTrigger asChild>
              <span className={STATUS_LINK} title="How much is loaded. Click for the figures.">
                {o.summary.files} {o.origin ? (o.summary.files === 1 ? "graph" : "graphs") : o.summary.files === 1 ? "file" : "files"} · {o.summary.resources.toLocaleString()} objects
              </span>
            </PopoverTrigger>
            <PopoverContent side="top" align="start" className="w-auto min-w-[220px] p-3 text-xs">
              <dl className="grid grid-cols-[auto_auto] gap-x-6 gap-y-1 [&_dd]:text-right [&_dd]:tabular-nums [&_dt]:text-muted-foreground">
                <dt>{o.origin ? "Graphs" : "Files"}</dt>
                <dd>{o.summary.files.toLocaleString()}</dd>
                <dt>Size</dt>
                <dd>{(o.summary.bytes / 1e6).toFixed(1)} MB</dd>
                <dt>Objects</dt>
                <dd>{o.summary.resources.toLocaleString()}</dd>
                <dt>Attributes</dt>
                <dd>{o.summary.properties.toLocaleString()}</dd>
                <dt>Classes</dt>
                <dd>{o.summary.classes.toLocaleString()}</dd>
                <dt>Dangling references</dt>
                <dd>{o.summary.dangling.toLocaleString()}</dd>
                <dt>Loaded in</dt>
                <dd>{o.load_ms.toFixed(0)} ms</dd>
              </dl>
            </PopoverContent>
          </Popover>
          {(ws?.orphans ?? 0) > 0 ? (
            <span className={cn(STATUS_LINK, "text-destructive")} onClick={app.showOrphans} title="Changes of the workspace that have no place in the data as it is now. They are kept with the workspace. Click to see them.">
              {ws!.orphans} {ws!.orphans === 1 ? "change" : "changes"} without a place
            </span>
          ) : null}
          {o.summary.dangling > 0 ? (
            <span className={cn(STATUS_LINK, "text-destructive")} title="References to objects that are in none of the loaded files. Click to list them." onClick={() => app.showProblemsOf("Reference to a missing object")}>
              {o.summary.dangling.toLocaleString()} dangling {o.summary.dangling === 1 ? "reference" : "references"}
            </span>
          ) : null}
          {v ? (
            <span
              className={cn(STATUS_LINK, v.errors > 0 ? "text-destructive" : "text-foreground")}
              title={v.from_rules > 0 ? `Schema checks plus ${v.from_rules.toLocaleString()} findings of the last rule run. Click to list.` : "Checked against the schema. Click to list."}
              onClick={() => (app.switchMode("data"), app.setTab("problems"))}
            >
              {v.errors.toLocaleString()} errors, {v.warnings.toLocaleString()} warnings
              {v.infos > 0 ? `, ${v.infos.toLocaleString()} notes` : ""}
            </span>
          ) : null}
          <span className={cn(STATUS_LINK, "text-foreground")} title="The schema used for descriptions, datatypes and checks. Click to choose another." onClick={app.schemaMenu}>
            {o.summary.schema ? `${o.summary.schema} schema` : st.pickedSchema ? "schema not available" : "no schema for this namespace"}
          </span>
          <span className="flex-1" />
          {st.loading ? <span>Loading…</span> : null}
        </>
      ) : (
        <>
          <span>No data loaded</span>
          {bare ? (
            <span className={cn(STATUS_LINK, "text-foreground")} title="The standard the studio shows. Click to show another." onClick={() => app.openStudio("")}>
              {bare.schema} schema
            </span>
          ) : (
            <span className={cn(STATUS_LINK, "text-foreground")} onClick={() => app.setStandards(true)}>
              Standards…
            </span>
          )}
        </>
      )}
      {st.sharing?.running ? <Shared scopes={st.sharing.scopes} kept={st.sharing.private} model={!!o} /> : null}
      {update ? (
        <span className={cn(STATUS_LINK, "text-primary")} title="A newer version of the app. Click to download it." onClick={() => app.setAbout({ look: false })}>
          Version {update.version} available
        </span>
      ) : null}
    </footer>
  );
}
