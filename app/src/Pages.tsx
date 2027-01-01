/** The pages and their tabs: what the right side of the window shows. */

import { Suspense } from "react";
import { Plus, X } from "lucide-react";
import { shortcut } from "./keys";
import ClassTable from "./ClassTable";
import { pageOf } from "./Plugins";
import Query from "./Query";
import Definition from "./Definition";
import { StudioHome, StudioPanel } from "./Studio";
import { Button } from "@/components/ui/button";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { useApp, type PageTab } from "./state";
import { ObjectPage } from "./ObjectPage";

const queryMenu = (_: unknown, res: number) => app.objectMenu(res, "query");

const cellMenu = (res: number, text: string) => app.objectMenu(res, "query", [{ label: "Copy Value", run: () => app.copy(text) }]);

/** The pages open side by side, as tabs over them. One page alone has no bar. */
export function PageTabs() {
  const tabs = useApp((st) => st.pageTabs);
  const front = useApp((st) => st.front);
  const renaming = useApp((st) => st.renaming);
  if (tabs.length <= 1) return null;
  return (
    <nav className="flex flex-none items-stretch gap-0.5 overflow-hidden border-b bg-muted px-1.5 pt-1">
      {tabs.map((t) => (
        // By id, so that a tab keeps its element (and a name being typed) while its page changes.
        <PageTabItem key={t.id} tab={t} on={t.id === front} renaming={renaming === t.id} />
      ))}
      <Hint text={`New tab (${shortcut("mod+T")})`}>
        <Button variant="ghost" size="icon-xs" className="self-center text-muted-foreground" onClick={() => app.newTab()} aria-label="New tab">
          <Plus className="size-3.5" />
        </Button>
      </Hint>
    </nav>
  );
}

function PageTabItem({ tab: t, on, renaming }: { tab: PageTab; on: boolean; renaming: boolean }) {
  const rename = (value: string) => app.renameTab(t.id, value === t.title ? "" : value);
  return (
    <span
      data-tab={t.id}
      className={cn("flex max-w-[220px] min-w-[60px] items-center gap-1.5 rounded-t-md border border-b-0 border-transparent py-1 pr-1.5 pl-3 text-muted-foreground hover:bg-accent", on && "-mb-px border-border bg-background text-foreground hover:bg-background")}
      title={`${t.name ? `${t.name}: ${t.title}` : t.title}\nDouble-click to rename, drag to reorder`}
      onPointerDown={(e) => app.dragTab(e, t.id)}
      onClick={(e) => {
        if (app.wasDragged()) return;
        app.switchTab(t.id);
        // The second click of a double click, counted here: the page change the first one starts must not lose it.
        if (e.detail === 2) app.setRenaming(t.id);
      }}
      onContextMenu={(e) => app.tabMenu(e, t)}
      onAuxClick={(e) => e.button === 1 && app.closeTab(t.id)}
    >
      {renaming ? (
        <input
          className="w-[140px] min-w-0 rounded-[3px] border border-primary bg-background px-1 text-foreground outline-none"
          defaultValue={t.name || t.title}
          ref={(el) => void (el && document.activeElement !== el && setTimeout(() => (el.focus(), el.select()), 0))}
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") rename(e.currentTarget.value);
            else if (e.key === "Escape") app.setRenaming(null);
          }}
          onBlur={(e) => useApp.getState().renaming === t.id && rename(e.currentTarget.value)}
        />
      ) : (
        <span className="min-w-0 truncate">{t.name || t.title || "New Tab"}</span>
      )}
      <Hint text={`Close tab (${shortcut("mod+W")})`}>
        <button
          className="-my-0.5 inline-flex size-[22px] flex-none items-center justify-center rounded text-muted-foreground hover:bg-border hover:text-foreground"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => (e.stopPropagation(), app.closeTab(t.id))}
          aria-label="Close tab"
        >
          <X className="size-3" />
        </button>
      </Hint>
    </span>
  );
}

export function StudioPages() {
  const st = useApp();
  if (st.mode !== "studio") return null;
  const def = st.page?.kind === "def" ? st.page : null;
  return (
    <div className="flex min-h-full items-start">
      <div className="min-w-0 flex-1">
        {def ? (
          <Definition key={def.iri} iri={def.iri} def={def.def} version={app.schemaTitle() ?? ""} onDefine={app.define} onListClass={app.listClass} onMenu={app.popup} studio={app.studioHooks()} profileTip={app.profileTip} />
        ) : (
          <StudioHome
            state={st.studio}
            effect={st.effect}
            schema={app.schemaTitle() ?? ""}
            hasModel={!!st.opened}
            onLibrary={st.keptCount > 0 ? app.addKept : undefined}
            onForm={app.openForm}
            onMore={app.projectMenu}
            onDefine={app.define}
            onInfer={app.defineFromData}
            onEnable={app.enableProject}
            onRemove={app.removeProject}
            onExport={app.exportProject}
            onImport={app.importProject}
            onProblems={app.showProblemsOf}
            onDropProfile={app.dropProfile}
          />
        )}
      </div>
      {def ? <StudioPanel iri={def.iri} def={def.def} state={st.studio} effect={st.effect} preview={st.preview} hasModel={!!st.opened} onProblems={app.showProblemsOf} onHome={app.showStudio} /> : null}
    </div>
  );
}

/** A page a plugin brought. What draws it may be fetched only now; until it is there the place stays empty. */
function PluginPage(props: { at: string; state: unknown; model: number }) {
  const page = pageOf(props.at);
  if (!page) return null;
  return (
    <Suspense fallback={null}>
      <page.component host={app.hostOf(props.at.split("/")[0])} state={props.state} model={props.model} />
    </Suspense>
  );
}

/** The pages of the data. They stay as they are while the studio is in front. */
export function DataPages() {
  const page = useApp((st) => st.page);
  const mode = useApp((st) => st.mode);
  const shape = useApp((st) => st.shape);
  const tableExport = useApp((st) => st.tableExport);
  const opened = useApp((st) => st.opened);
  const edit = useApp((st) => st.edit);
  const linked = app.hasSchema();
  return (
    <div style={{ display: mode === "data" ? "contents" : "none" }}>
      {page?.kind === "query" ? <Query epoch={JSON.stringify([opened?.paths, edit])} onSelect={app.select} exportNonce={tableExport} onMenu={queryMenu} /> : null}
      {page?.kind === "table" ? <ClassTable key={page.info.problems ? `?${page.info.nonce}` : page.info.class} info={page.info} onSelect={app.select} onDefine={linked ? app.define : undefined} onDefineNew={linked ? app.defineOne : undefined} onMenu={cellMenu} exportNonce={tableExport} /> : null}
      {page?.kind === "plugin" ? <PluginPage key={page.key} at={page.key} state={page.state} model={shape} /> : null}
      {!page || page.kind === "def" || page.kind === "studio" ? <div className="p-6 text-muted-foreground">Select an object to see its attributes, or a class in the Classes list to see its objects as a table.</div> : null}
      {page?.kind === "object" ? <ObjectPage d={page.detail} /> : null}
    </div>
  );
}
