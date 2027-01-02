import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogBody } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Hint } from "@/components/hint";
import { item, Pill, Twisty } from "@/components/bits";
import { cn } from "@/lib/utils";

export type RuleFile = {
  name: string;
  title: string;
  rules: number;
  sparql: number;
  shared: boolean;
  scope: number;
  groups: string[];
  error: string;
};
export type RuleSet = { id: string; title: string; applies: boolean; files: RuleFile[] };

const KEY = "cimlens.rules.chosen";
const key = (set: RuleSet, file: RuleFile) => `${set.id}/${file.name}`;
const runnable = (s: RuleSet) => s.files.filter((f) => !f.shared);

/**
 * Choose which rule files to run on the loaded model. A file is the unit the
 * rule engine works through, so it is also what can be chosen and what the
 * progress counts.
 */
export default function Rules(props: { onClose: () => void; onRun: (chosen: string[]) => void; onStandards: () => void }) {
  const [sets, setSets] = useState<RuleSet[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<Set<string>>(new Set());

  useEffect(() => {
    let live = true;
    (async () => {
      // The rule sets are the Rules plugin's to know: it is asked as any plugin's interface asks its plugin.
      const list = await invoke<RuleSet[]>("plugin_call", { plugin: "rules", method: "list", payload: null, selected: null });
      if (!live) return;
      list.sort((a, b) => Number(b.applies) - Number(a.applies));
      const known = new Set(list.flatMap((s) => (s.applies ? s.files.filter((f) => !f.shared).map((f) => key(s, f)) : [])));
      let before: string[] | null = null;
      try {
        before = JSON.parse(localStorage.getItem(KEY) ?? "null");
      } catch {
        before = null;
      }
      // First time: the quick files, so a first run shows something within seconds.
      const start = before ? before.filter((k) => known.has(k)) : list.flatMap((s) => (s.applies ? s.files.filter((f) => !f.shared && f.sparql === 0).map((f) => key(s, f)) : []));
      setChosen(new Set(start));
      setOpen(new Set(list.filter((s) => s.applies).map((s) => s.id)));
      setSets(list);
    })();
    return () => {
      live = false;
    };
  }, []);

  const count = (s: RuleSet) => runnable(s).filter((f) => chosen.has(key(s, f))).length;
  const total = useMemo(() => (sets ?? []).reduce((n, s) => n + (s.applies ? runnable(s).filter((f) => chosen.has(key(s, f))).length : 0), 0), [sets, chosen]);
  const slow = useMemo(() => (sets ?? []).some((s) => s.applies && runnable(s).some((f) => f.sparql > 0 && chosen.has(key(s, f)))), [sets, chosen]);

  const pick = (s: RuleSet, which: (f: RuleFile) => boolean) =>
    setChosen((now) => {
      const next = new Set(now);
      for (const f of runnable(s)) {
        if (which(f)) next.add(key(s, f));
        else next.delete(key(s, f));
      }
      return next;
    });
  const toggle = (k: string, on: boolean) =>
    setChosen((now) => {
      const next = new Set(now);
      if (on) next.add(k);
      else next.delete(k);
      return next;
    });
  const fold = (id: string) =>
    setOpen((now) => {
      const next = new Set(now);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const run = () => {
    const list = [...chosen];
    localStorage.setItem(KEY, JSON.stringify(list));
    props.onRun(list);
  };

  return (
    <Dialog
      title="Run rules"
      onClose={props.onClose}
      dismiss="Cancel"
      note={
        slow
          ? "The selection includes SPARQL rules. On a large model they can take minutes and several GB of memory; the run can be stopped at any time."
          : "Rules of a profile look at that profile's files; those that compare profiles look at the whole model. Findings join the Problems list when the run ends."
      }
      primary={
        <Button disabled={total === 0} onClick={run}>
          {total === 0 ? "Run" : `Run ${total} ${total === 1 ? "file" : "files"}`}
        </Button>
      }
    >
      <DialogBody>
        {!sets ? (
          <p className="mt-0.5 mb-1.5 text-muted-foreground">Reading rule sets…</p>
        ) : (
          <>
            {sets.length === 0 ? (
              <>
                <p className="mt-0.5 mb-1.5">No rule sets are installed yet.</p>
                <p className="mt-0.5 mb-1.5 text-muted-foreground">
                  ENTSO-E publishes the constraints for CGMES 3.0, the network codes and QoCDC for CGMES 2.4.15.{" "}
                  <span className="cursor-pointer text-foreground hover:underline" onClick={props.onStandards}>
                    Download them under Settings → Standards
                  </span>
                </p>
              </>
            ) : null}
            {sets.map((s) => (
              <section key={s.id} className="border-t py-1.5 first:border-t-0">
                <div className="flex items-center gap-2 py-0.5">
                  <Hint text={open.has(s.id) ? "Hide the files" : "Show the files"}>
                    <Button variant="ghost" size="icon-sm" onClick={() => fold(s.id)}>
                      <Twisty open={open.has(s.id)} />
                    </Button>
                  </Hint>
                  <b className={cn(!s.applies && "font-normal text-muted-foreground")}>{s.title}</b>
                  <span className="text-muted-foreground">{s.applies ? `${count(s)} of ${runnable(s).length} files` : "written for another CIM version than this model"}</span>
                  <span className="flex-1" />
                  {s.applies ? (
                    <>
                      <Button variant="outline" size="sm" onClick={() => pick(s, () => true)}>
                        All
                      </Button>
                      <Hint text="Only files without SPARQL rules: these finish quickly">
                        <Button variant="outline" size="sm" onClick={() => pick(s, (f) => f.sparql === 0)}>
                          Quick ones
                        </Button>
                      </Hint>
                      <Button variant="outline" size="sm" onClick={() => pick(s, () => false)}>
                        None
                      </Button>
                    </>
                  ) : null}
                </div>
                {s.applies && open.has(s.id)
                  ? runnable(s).map((f) => (
                      <label key={f.name} className={cn(item(), "pr-1 pl-[30px]")} title={f.name}>
                        <Checkbox checked={chosen.has(key(s, f))} onCheckedChange={(on) => toggle(key(s, f), on === true)} />
                        <span className="truncate">{f.title}</span>
                        {f.error ? (
                          <Pill variant="bad" className="flex-none" title={f.error}>
                            unreadable
                          </Pill>
                        ) : null}
                        <span className="flex-1" />
                        {f.sparql > 0 ? (
                          <Pill className="flex-none" title="SPARQL rules are the slow kind: on a large model a file can take minutes">
                            {f.sparql} SPARQL
                          </Pill>
                        ) : null}
                        <span className="w-20 flex-none text-right text-muted-foreground tabular-nums">{f.rules.toLocaleString()} rules</span>
                      </label>
                    ))
                  : null}
              </section>
            ))}
          </>
        )}
      </DialogBody>
    </Dialog>
  );
}
