/** The bar at the top: the way back and forth, the filter box and what a model can be asked for. */

import { ChevronLeft, ChevronRight, Search } from "lucide-react";
import { MAC, shortcut } from "./keys";
import { Button } from "@/components/ui/button";
import { Hint } from "@/components/hint";
import { Segmented, segment } from "@/components/segmented";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { useApp } from "./state";

const PENDING = "border-primary text-primary hover:text-primary";

export function Toolbar() {
  const st = useApp();
  const { ws, opened, trail, studio, edit, page } = st;
  return (
    <header className={cn("flex flex-none items-center gap-1.5 border-b bg-muted px-2 py-1.5", MAC && "pl-[84px]")} data-tauri-drag-region>
      <Hint text={`Back (${shortcut("mod+[")})`}>
        <Button variant="ghost" size="icon-sm" onClick={() => app.step(-1)} disabled={trail.at <= 0} aria-label="Back">
          <ChevronLeft className="size-4" />
        </Button>
      </Hint>
      <Hint text={`Forward (${shortcut("mod+]")})`}>
        <Button variant="ghost" size="icon-sm" onClick={() => app.step(1)} disabled={trail.at >= trail.items.length - 1} aria-label="Forward">
          <ChevronRight className="size-4" />
        </Button>
      </Hint>
      <span
        className="mr-1.5 ml-1 max-w-[50%] min-w-[60px] flex-initial truncate font-semibold"
        data-tauri-drag-region
        title={[ws?.path ?? (app.holds() ? "This workspace has not been saved yet." : ""), ...(opened?.origin ? opened.origin.notes : (opened?.paths ?? []))].filter(Boolean).join("\n")}
      >
        {app.docName()}
        {ws && !ws.untitled && app.dataName() ? <span className="font-normal text-muted-foreground"> · {app.dataName()}</span> : null}
      </span>
      {app.holds() && (ws!.dirty || !ws!.untitled) ? (
        ws!.dirty ? (
          <Hint
            text={`${ws!.untitled ? "This workspace has not been saved yet." : "The workspace has changed since it was saved."} Click to save it (${shortcut("mod+S")}): the changes to the data and the profiles of the studio go into the workspace file. The loaded files stay as they are.${ws!.untitled ? " Until then a draft is kept, and comes back when the app starts." : ""}`}
          >
            <Button variant="outline" size="sm" className={PENDING} onClick={() => app.saveWorkspace()}>
              {ws!.untitled ? "Not saved" : "Edited"}
            </Button>
          </Hint>
        ) : (
          <span className="ml-1.5 text-[12px] text-muted-foreground" title={`Everything is in ${ws!.path}`}>
            Saved
          </span>
        )
      ) : null}
      {opened || st.bare ? (
        <Segmented
          value={st.mode}
          onChange={app.switchMode}
          options={[
            { value: "data", label: "Data", disabled: !opened, hint: opened ? "The loaded model: its objects, their values and what is wrong with them" : "No data is loaded. Open files or a data source from the File menu." },
            { value: "studio", label: "Studio", disabled: !app.hasSchema(), hint: app.hasSchema() ? `The schema the model is read against, and the profiles of your own (${shortcut("mod+4")})` : "No schema fits this model's namespace" },
          ]}
        />
      ) : null}
      <span className="flex-1 self-stretch" data-tauri-drag-region />
      {opened || st.bare ? (
        <Hint text={`Go to an object, a class or an attribute by name or mRID (${shortcut("mod+P")})`}>
          <Button variant="ghost" size="icon-sm" onClick={() => app.setPalette(true)} aria-label="Go to">
            <Search className="size-4" />
          </Button>
        </Hint>
      ) : null}
      {(studio?.steps.changes ?? 0) > 0 ? (
        <Hint text={`Changes to ${app.project()?.title} since the workspace was opened. Saving the workspace keeps them; undo takes them back.`}>
          <Button variant="outline" size="sm" className="border-own text-own hover:text-own" onClick={app.showStudio}>
            {studio!.steps.changes} profile {studio!.steps.changes === 1 ? "change" : "changes"}
          </Button>
        </Hint>
      ) : null}
      {edit.changes > 0 ? (
        <Hint text={`Changes to the data. They are kept with the workspace, not written into the loaded files. Review or export them (${shortcut("mod+shift+D")})`}>
          <Button variant="outline" size="sm" className={PENDING} onClick={() => app.showChanges()}>
            {edit.changes} {edit.changes === 1 ? "change" : "changes"}
          </Button>
        </Hint>
      ) : null}
      {/* Views of the data; the studio has none of them. Go to is in the menu. */}
      {st.mode === "data" ? (
        <span className="inline-flex flex-none">
          {/* What plugins have to show of this model. */}
          {app.offeredPages(st.offered).map((x) => (
            <Hint key={x.key} text={x.page.hint ?? x.page.title}>
              <button className={segment(page?.kind === "plugin" && page.key === x.key)} onClick={() => app.showPage(x.key)}>
                {x.page.title}
              </button>
            </Hint>
          ))}
          <Hint text={`Ask the model with SPARQL (${shortcut("mod+shift+K")})`}>
            <button className={segment(page?.kind === "query")} onClick={app.showQuery} disabled={!opened}>
              Query
            </button>
          </Hint>
        </span>
      ) : null}
    </header>
  );
}
