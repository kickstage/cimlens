/** The list beside the page: the tabs of the model, the studio's side, and the rows of either. */

import { X } from "lucide-react";
import { shortcut } from "./keys";
import { StudioSide } from "./Studio";
import VirtualList from "./VirtualList";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Hint } from "@/components/hint";
import { segment } from "@/components/segmented";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { allProblems, TABS, useApp } from "./state";

const EMPTY: Record<string, string> = {
  hierarchy: "No regions, substations or voltage levels in this model. Use the Classes tab.",
  classes: "No objects.",
  models: "No model headers (md:FullModel) found.",
  search: 'No matches. Check the class, profile and container filters, or put the text in "double quotes" to look in every value.',
  schema: "No class or attribute of the standard matches.",
  problems: "No problems found by the schema checks.",
};

// What the views are handed stays the same from one drawing to the next, so that they are drawn again only for what they show.
const listMenu = (res: number) => app.objectMenu(res, "list");

const groupClick = (name: string) => app.view() === "classes" && app.showTable(name);
const groupMenu = (name: string, depth: number) => (app.view() === "classes" ? depth === 0 && app.classMenu(name) : app.view() === "problems" && app.problemMenu(name));

/** The left side: the lists of the data or the studio's projects, the filter over them, and the list on show. */
export function Side() {
  const st = useApp();
  const { opened, validation, page } = st;
  const inSchema = app.inSchema();
  const inProblems = app.inProblems();
  const view = app.view();
  const count = validation ? ` ${allProblems(validation).toLocaleString()}` : "";
  const profiles = opened?.summary.profiles ?? [];
  /** What stands under the filter box: profiles, the container filtered to, and how much is left. */
  const filterLine = (inSchema ? st.sheets.length > 1 : profiles.length > 1) || (!inSchema && (inProblems ? !!validation : !!st.scope || !!st.found));
  const plainList = !inSchema && !inProblems;
  return (
    <>
      {st.mode === "data" ? (
        <Tabs value={st.tab} onValueChange={app.setTab} className="flex-none border-b bg-muted px-2 py-1.5">
          <TabsList className="w-full">
            {[...TABS, { id: "problems", label: `Problems${count}` }].map((t) => (
              <TabsTrigger key={t.id} value={t.id}>
                {t.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      ) : (
        <StudioSide state={st.studio} home={page?.kind !== "def"} onSelect={app.studioSelect} onForm={app.openForm} onAdd={app.addMenu} onStep={app.studioStep} onHome={app.showStudio} />
      )}
      <div className="flex flex-none flex-col gap-1.5 border-b px-2 py-1.5">
        <div className="flex min-w-0 items-center gap-1.5">
          <Hint text={`Filter the list (${shortcut("mod+F")}); Escape takes the filter off. Several words narrow the match. Text in "double quotes" is looked for in every value and reference, not only in names.`}>
            <Input
              ref={(el) => void (app.searchBox.current = el)}
              className="min-w-0 flex-1"
              type="search"
              autoCorrect="off"
              spellCheck={false}
              placeholder={inSchema ? "Find a class or attribute" : inProblems ? "Filter problems" : "Filter by name or mRID"}
              value={app.boxText()}
              onChange={(e) => app.type(e.currentTarget.value)}
            />
          </Hint>
          {plainList ? (
            <div className="min-w-[90px] flex-[0_1_170px]" title="Show only objects of one class">
              <NativeSelect className="w-full" value={st.klass} onChange={(e) => app.pickClass(e.currentTarget.value)}>
                <NativeSelectOption value="">All classes</NativeSelectOption>
                {st.classes.map((c) => (
                  <NativeSelectOption key={c.name} value={c.name}>
                    {c.name} ({c.count.toLocaleString()})
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </div>
          ) : null}
          {inProblems && !inSchema ? (
            <Hint text="The problems the list shows as a table, a finding a row: sort by any column, export as CSV. It follows the filter.">
              <Button variant="outline" size="sm" className="flex-none" disabled={!validation} onClick={app.showProblemsTable}>
                Table
              </Button>
            </Hint>
          ) : null}
          {inProblems && !inSchema ? (
            <Hint text={`Check the model with rule sets beyond the schema checks (${shortcut("mod+R")})`}>
              <Button variant="outline" size="sm" className="flex-none" disabled={!!st.ruleRun} onClick={() => app.setRulesDialog(true)}>
                Run rules…
              </Button>
            </Hint>
          ) : null}
        </div>
        {filterLine ? (
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {inSchema && st.sheets.length > 1 ? (
              <span className="flex flex-wrap gap-[3px]">
                {st.sheets.map((x) => (
                  <button
                    key={x.name}
                    className={cn(segment(st.sheetPick.includes(x.name)), "ml-0 h-5 rounded px-1.5 text-xs font-semibold first:rounded last:rounded", !st.sheetPick.includes(x.name) && "text-muted-foreground")}
                    title={`${app.profileTip(x.name)}\n\nClick to show only what this profile defines.`}
                    onClick={() => app.toggleSheet(x.name)}
                  >
                    {x.name}
                  </button>
                ))}
              </span>
            ) : null}
            {!inSchema && profiles.length > 1 ? (
              <span className="inline-flex">
                {profiles.map((p) => (
                  <button
                    key={p.name}
                    className={cn(segment((st.profiles & p.bit) !== 0), "h-5 px-1.5 text-xs font-semibold", (st.profiles & p.bit) === 0 && "text-muted-foreground")}
                    title={`${app.profileTip(p.name)}\n\n${p.files} file${p.files === 1 ? "" : "s"} loaded. Click to show only what belongs to it.`}
                    onClick={() => app.toggleProfile(p.bit)}
                  >
                    {p.name}
                  </button>
                ))}
              </span>
            ) : null}
            {plainList && st.scope ? (
              <Hint text="Remove the container filter">
                <button className="inline-flex h-5 max-w-[260px] items-center gap-1 rounded bg-selected px-1.5 text-primary" onClick={app.clearScope}>
                  <span className="truncate">in {st.scope.label}</span>
                  <X className="size-3 flex-none" />
                </button>
              </Hint>
            ) : null}
            <span className="ml-auto flex items-center gap-2 text-xs whitespace-nowrap text-muted-foreground">
              {inProblems && !inSchema && validation ? (
                <span>
                  {st.problemsLeft.toLocaleString()} of {allProblems(validation).toLocaleString()} problems
                </span>
              ) : null}
              {plainList && st.found ? (
                <span title={`Found in ${(st.found.micros / 1000).toFixed(1)} ms. A filter lists what matches in the whole model, whichever of Hierarchy, Classes and Models is on show.`}>
                  {st.found.total.toLocaleString()} {st.found.total === 1 ? "match" : "matches"}
                </span>
              ) : null}
              {plainList && app.filtering() ? (
                <Hint text="Go on from this filter in the query builder: add conditions on attributes, choose columns, save the query and export what it finds">
                  <Button variant="outline" size="xs" className="text-foreground" onClick={app.refineFilter}>
                    Refine…
                  </Button>
                </Hint>
              ) : null}
            </span>
          </div>
        ) : null}
      </div>
      <VirtualList
        view={view}
        epoch={st.epoch}
        selected={app.detail()?.res ?? null}
        selectedDef={page?.kind === "def" ? page.iri : null}
        onSelect={app.select}
        onDefine={app.define}
        onGroup={groupClick}
        onGroupMenu={groupMenu}
        onDefMenu={app.defMenu}
        onMenu={listMenu}
        empty={
          view !== "problems"
            ? EMPTY[view]
            : !validation
              ? "Checking the model…"
              : st.problemQuery || st.profiles
                ? "No problems match the filter."
                : validation.schema
                  ? EMPTY.problems
                  : "No dangling references. Other checks need a schema, and none is bundled for this model's namespace."
        }
        jump={st.jump}
      />
    </>
  );
}
