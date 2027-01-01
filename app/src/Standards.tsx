import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Hint } from "@/components/hint";
import { ClassBadge, Pill } from "@/components/bits";
import { useEvent, useLatest } from "@/lib/hooks";
import { cn } from "@/lib/utils";

type Entry = {
  id: string;
  title: string;
  version: string;
  kind: "schema" | "rules" | "project";
  about: string;
  source: string;
  licence: string;
  state: "bundled" | "installed" | "available" | "project";
  enabled: boolean;
  downloadable: boolean;
  namespace: string;
  files: number;
  installed: number;
  commit: string;
};

/** What the last look for updates found, kept while the app runs: GitHub answers a limited number of questions an hour. */
let lastLook: { at: number; ids: string[] } | null = null;

const day = (seconds: number) => new Date(seconds * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });

const projectId = (e: Entry) => e.id.replace(/^project-/, "");

/** The second line: where it is from and how old the copy is. */
const facts = (e: Entry) => {
  if (e.state === "bundled") return "Ships with the app and is updated with it";
  if (e.state === "available") return e.about;
  if (e.state === "project") return `${e.files} ${e.files === 1 ? "definition" : "definitions"} · ${e.about.split(":")[0]}`;
  if (!e.downloadable) return `${e.files} ${e.files === 1 ? "file" : "files"} from ${e.source} · added ${day(e.installed)}`;
  return `${e.files} files · downloaded ${day(e.installed)}`;
};
/** Everything else there is to know, on hovering the name. */
const more = (e: Entry) => [e.about, e.namespace && `Namespace ${e.namespace}`, e.source, e.licence, e.commit && `Commit ${e.commit.slice(0, 7)}`].filter(Boolean).join("\n");

/** One line of a group: what it is on the left, what can be done with it on the right. */
const ROW = "flex items-center gap-2.5 border-t py-1.5";

/**
 * What models are read against, in three groups: the schemas of the standard
 * (shipped with the app or downloaded), the user's own (profiles of the studio
 * and RDFS files from disk), and the rule sets. A tick means "use it for models
 * it fits"; the loaded model is read again on every change.
 */
export default function Standards(props: {
  /** The switch between the parts of the settings, of which this is one. */
  nav?: ReactNode;
  inUse: string[];
  /** What the loaded model is read against, as the status bar says it; empty without a model or a schema. */
  schema: string;
  onClose: () => void;
  onChanged: () => void;
  /** Go to a profile in the studio; absent where there is no studio to go to. */
  onOpenProject?: (id: string) => void;
}) {
  const [entries, setEntries] = useState<Entry[]>([]);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  /** Packages with a newer copy at the source; null until that is known. */
  const [updates, setUpdates] = useState<string[] | null>(() => (lastLook && Date.now() - lastLook.at < 600_000 ? lastLook.ids : null));
  const [looking, setLooking] = useState(false);
  const [lookError, setLookError] = useState("");
  const updatesNow = useLatest(updates);
  const onChanged = useEvent(props.onChanged);

  const look = async () => {
    setLooking(true);
    setLookError("");
    try {
      const ids = await invoke<string[]>("standards_updates");
      lastLook = { at: Date.now(), ids };
      setUpdates(ids);
    } catch (e) {
      // Said in the dialog's words; what the system said is behind it for whoever needs it.
      setLookError(`Could not look for updates (${String(e).replace(/^Could not look for updates:?\s*/, "")}).`);
    } finally {
      setLooking(false);
    }
  };

  useEffect(() => {
    let live = true;
    invoke<Entry[]>("standards_list").then((list) => {
      if (!live) return;
      setEntries(list);
      if (!updatesNow.current && list.some((e) => e.state === "installed" && e.downloadable)) look();
    });
    return () => {
      live = false;
    };
  }, []);

  /** Run a library command, then show the list as it is now. */
  const run = async (what: string, command: string, args: Record<string, unknown>) => {
    if (busy) return;
    setBusy(what);
    setError("");
    try {
      await invoke(command, args);
      setEntries(await invoke<Entry[]>("standards_list"));
      if (command === "standards_download" && lastLook) {
        lastLook = { at: lastLook.at, ids: lastLook.ids.filter((id) => id !== args.id) };
        setUpdates(lastLook.ids);
      }
      onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  };

  const addFiles = async () => {
    const picked = await openDialog({
      multiple: true,
      title: "Add RDFS schema files",
      filters: [{ name: "RDFS (RDF/XML or zip)", extensions: ["rdf", "xml", "zip"] }],
    });
    if (picked) run("import", "standards_import", { paths: Array.isArray(picked) ? picked : [picked] });
  };

  const toggle = (e: Entry, enabled: boolean) =>
    e.kind === "project" ? run(e.id, "studio_enable", { id: projectId(e), enabled }) : run(e.id, "standards_enable", { id: e.id, enabled });

  /**
   * What a row means for the model that is open, in words: a tick alone does not say it,
   * since a ticked schema is only used for the models it fits.
   */
  const role = (e: Entry): { text: string; why: string; on: boolean } | null => {
    if (e.kind === "rules" || e.state === "available") return null;
    if (!e.enabled) return { text: "Off", why: "Not used for any model. Tick it to use it for the models it fits.", on: false };
    if (!props.schema && props.inUse.length === 0) return null;
    if (props.inUse.includes(e.id)) return { text: "Used for this model", why: "The loaded model is read against it.", on: true };
    return {
      text: "Not for this model",
      why: e.kind === "project" ? `${e.about} The loaded model is read against something else.` : `The loaded model does not use its namespace, ${e.namespace}.`,
      on: false,
    };
  };

  const row = (e: Entry) => {
    const ticks = e.kind !== "rules";
    const fresh = e.state === "installed" && e.downloadable && updates !== null && !updates.includes(e.id);
    const r = role(e);
    const stale = e.state === "installed" && e.downloadable && !!updates?.includes(e.id);
    const off = e.state === "available" || (ticks && !e.enabled);
    return (
      <div key={e.id} className={ROW}>
        {ticks ? (
          <Hint text={e.enabled ? "Used for the models it fits. Untick to leave it out." : "Not used. Tick to use it for the models it fits."}>
            <Checkbox className="flex-none" checked={e.enabled} disabled={e.state === "available" || busy !== ""} onCheckedChange={(on) => toggle(e, on === true)} />
          </Hint>
        ) : null}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2" title={more(e)}>
            <b className={cn(off && "font-normal")}>{e.title}</b>
            {e.kind === "project" ? <ClassBadge own>Studio</ClassBadge> : null}
            {stale ? (
              <Pill variant="update" title="The files changed at the source since this copy was downloaded">
                update available
              </Pill>
            ) : null}
          </div>
          <div className="truncate text-xs text-muted-foreground">{facts(e)}</div>
        </div>
        <div className="flex flex-none items-center gap-1.5">
          {r ? (
            <span className={cn("mr-1.5 text-xs whitespace-nowrap", r.on ? "font-semibold text-primary" : "text-muted-foreground")} title={r.why}>
              {r.text}
            </span>
          ) : null}
          {fresh ? <span className="text-xs text-muted-foreground">Up to date</span> : null}
          {e.state === "available" ? (
            <Button variant="outline" size="sm" disabled={busy !== ""} onClick={() => run(e.id, "standards_download", { id: e.id })}>
              {busy === e.id ? "Downloading…" : "Download"}
            </Button>
          ) : null}
          {stale ? (
            <Button size="sm" disabled={busy !== ""} onClick={() => run(e.id, "standards_download", { id: e.id })}>
              {busy === e.id ? "Updating…" : "Update"}
            </Button>
          ) : null}
          {e.kind === "project" && props.onOpenProject ? (
            <Button variant="outline" size="sm" disabled={busy !== ""} onClick={() => props.onOpenProject!(projectId(e))}>
              Open in Studio
            </Button>
          ) : null}
          {e.state === "installed" ? (
            <Hint text={e.downloadable ? "Delete this copy from this computer. It can be downloaded again." : "Take these files out of the app. The files you added them from stay where they are."}>
              <Button variant="ghost" size="sm" className="text-muted-foreground" disabled={busy !== ""} onClick={() => run(e.id, "standards_remove", { id: e.id })}>
                {e.downloadable ? "Delete" : "Remove"}
              </Button>
            </Hint>
          ) : null}
        </div>
      </div>
    );
  };

  const group = (p: { title: string; note: string; rows: Entry[]; action?: ReactNode; empty?: string }) => (
    <section className="mb-3.5">
      <div className="flex items-end gap-3 pt-3 pb-1.5">
        <div className="min-w-0 flex-1">
          <h3 className="m-0 font-semibold">{p.title}</h3>
          <p className="mt-px mb-0 text-xs text-muted-foreground">{p.note}</p>
        </div>
        {p.action}
      </div>
      {p.rows.length > 0 ? p.rows.map(row) : <div className={cn(ROW, "text-muted-foreground")}>{p.empty}</div>}
    </section>
  );

  /** How the look for updates went, beside the button that repeats it. */
  const lookNote = () => {
    if (lookError) return lookError;
    if (looking) return "";
    const downloaded = entries.filter((e) => e.state === "installed" && e.downloadable).length;
    if (updates === null || downloaded === 0) return "Downloads come from ENTSO-E's library on GitHub. Nothing about your model is sent.";
    return updates.length === 0 ? "Everything downloaded is up to date." : `${updates.length} ${updates.length === 1 ? "update" : "updates"} available.`;
  };

  const standard = entries.filter((e) => e.kind === "schema" && (e.state === "bundled" || e.downloadable));
  const own = entries.filter((e) => e.kind === "project" || (e.kind === "schema" && e.state === "installed" && !e.downloadable));
  const rules = entries.filter((e) => e.kind === "rules");

  return (
    <Dialog
      title={props.nav ? "Settings" : "Standards"}
      nav={props.nav}
      subtitle={props.schema ? `This model is read against ${props.schema}` : undefined}
      // The settings keep their height from part to part, so the switch stays where it was clicked.
      className={cn(props.nav && "h-[min(560px,76vh)]")}
      onClose={props.onClose}
      actions={
        <Hint text="Ask GitHub whether the downloaded packages changed since">
          <Button variant="outline" onClick={look} disabled={looking || busy !== ""}>
            {looking ? "Looking for updates…" : "Check for Updates"}
          </Button>
        </Hint>
      }
      note={lookNote()}
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogBody className="flex-1 pb-1">
        {group({ title: "Standard schemas", note: "Where names, descriptions, datatypes and the schema checks come from. A model gets the ticked schemas of its CIM version.", rows: standard })}
        {group({
          title: "Your extensions",
          note: "Profiles made in the Studio and RDFS files added from disk, laid over the standard schema they extend.",
          rows: own,
          empty: "None yet. Make a profile in the Studio, or add the RDFS files of a project or vendor extension.",
          action: (
            <Button variant="outline" className="flex-none" onClick={addFiles} disabled={busy !== ""}>
              {busy === "import" ? "Adding…" : "Add RDFS files…"}
            </Button>
          ),
        })}
        {group({ title: "Rule sets", note: "SHACL constraints, run on demand with Model ▸ Run Rules….", rows: rules })}
      </DialogBody>
    </Dialog>
  );
}
