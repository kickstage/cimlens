import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { message, open as openDialog } from "@tauri-apps/plugin-dialog";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Hint } from "@/components/hint";
import { Pill } from "@/components/bits";
import { cn } from "@/lib/utils";

/** What a plugin may reach outside its sandbox. */
type Grants = { network: string[]; env: string[]; trust_roots: boolean };
type Plugin = {
  id: string;
  title: string;
  version: string;
  author: string;
  description: string;
  website: string;
  /** When it was installed or last replaced, in seconds since 1970; 0 for a part of CIMlens or a file. */
  updated: number;
  /** The part of the settings that is this plugin's, where it has one. */
  settings?: string | null;
  /** What it brings, each as its kind and title. */
  brings: [string, string][];
  ui: boolean;
  asks: Grants;
  enabled: boolean;
  error: string | null;
  /** For a file: the version of the same plugin that is installed now. */
  replaces: string | null;
  /** Part of this CIMlens. */
  standard?: boolean;
};

export const PLUGIN_EXTENSION = "cimlensplugin";
export const isPlugin = (path: string) => path.toLowerCase().endsWith(`.${PLUGIN_EXTENSION}`);

const KINDS: Record<string, [string, string]> = {
  source: ["data source", "data sources"],
  format: ["file format", "file formats"],
  exporter: ["export", "exports"],
  check: ["check", "checks"],
  command: ["command", "commands"],
  page: ["view", "views"],
};

/** What a plugin brings, in a line: by name where it is little, counted where it is much. */
const brings = (p: Plugin) => {
  if (p.brings.length === 0) return p.ui ? "A user interface" : "Brings nothing";
  const parts = Object.entries(KINDS).flatMap(([kind, [one, many]]) => {
    const titles = p.brings.filter((b) => b[0] === kind).map((b) => b[1].replace(/…$/, ""));
    if (titles.length === 0) return [];
    return [titles.length <= 2 ? `${titles.length === 1 ? one : many} ${titles.map((t) => `“${t}”`).join(" and ")}` : `${titles.length} ${many}`];
  });
  const line = parts.join(", ") + (p.ui ? ", with a user interface of its own" : "");
  return line.charAt(0).toUpperCase() + line.slice(1);
};

/** What a plugin may reach, as sentences; none where it runs sealed off. */
const reach = (asks: Grants) => {
  const out: string[] = [];
  if (asks.network.length > 0) {
    const places = asks.network.map((n) => n.replace(/\{(\w+)\}/g, "‹$1›").replace(/\*/g, "any"));
    out.push(`Connects to ${places.join(", ")}${asks.network.some((n) => n.includes("{")) ? " (the server you enter when you use it)" : ""}`);
  }
  if (asks.env.length > 0) out.push(`Reads the environment ${asks.env.length === 1 ? "variable" : "variables"} ${asks.env.join(", ")}`);
  if (asks.trust_roots) out.push("Gets the list of certificates this computer trusts");
  return out;
};

/** One line of a group: what it is on the left, what can be done with it on the right. */
const ROW = "flex items-start gap-2.5 border-t py-2";
/** A day as this computer writes it. */
const day = (seconds: number) => new Date(seconds * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
/** A web address without what every one has. */
const host = (url: string) => url.replace(/^https?:\/\//, "").replace(/\/$/, "");

/**
 * The plugins: the ones CIMlens comes with, which are always there, and the ones installed from files,
 * which can be switched off and removed. A file is looked at first: what it brings and what it asks
 * to reach is shown before anything is kept of it.
 */
export default function PluginManager(props: {
  /** The switch between the parts of the settings, of which this is one. */
  nav?: ReactNode;
  /** A plugin file that was opened with the app or dropped on the window: asked about at once. */
  install?: string;
  /** Go to another part of the settings: the one a plugin is set up in. */
  onSettings?: (section: string) => void;
  onClose: () => void;
}) {
  const [rows, setRows] = useState<Plugin[]>([]);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  /** A file that was looked at and waits for a yes. */
  const [asked, setAsked] = useState<{ path: string; plugin: Plugin } | null>(null);

  const inspect = async (path: string) => {
    setError("");
    setBusy("inspect");
    try {
      setAsked({ path, plugin: await invoke<Plugin>("plugin_inspect", { path }) });
    } catch (e) {
      setAsked(null);
      setError(String(e));
    } finally {
      setBusy("");
    }
  };

  useEffect(() => {
    let live = true;
    invoke<Plugin[]>("plugins_installed").then((list) => {
      if (!live) return;
      setRows(list);
      if (props.install) inspect(props.install);
    });
    return () => {
      live = false;
    };
  }, []);

  /** Run a command of the manager; each answers with the list as it is then. */
  const run = async (what: string, command: string, args: Record<string, unknown>) => {
    if (busy) return;
    setBusy(what);
    setError("");
    try {
      setRows(await invoke<Plugin[]>(command, args));
      setAsked(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  };

  const drop = async (x: Plugin) => {
    const go = "Uninstall";
    const answer = await message("The plugin is deleted from this computer, and no workspace runs with it any more. It can be installed again from its file.\n\nTo have it out of this workspace only, disable it.", { title: `Uninstall ${x.title}?`, kind: "warning", buttons: { ok: go, cancel: "Cancel" } });
    if (answer === go || answer === "Ok") run(x.id, "plugin_remove", { id: x.id });
  };

  const pick = async () => {
    const picked = await openDialog({ title: "Install a plugin", filters: [{ name: "CIMlens plugin", extensions: [PLUGIN_EXTENSION] }] });
    if (typeof picked === "string") inspect(picked);
  };

  const row = (x: Plugin) => {
    const off = !x.standard && !x.enabled;
    return (
      <div key={x.id} className={ROW}>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2" title={x.description}>
            <b className={cn(off && "font-normal text-muted-foreground")}>{x.title}</b>
            {off ? <Pill title="Installed, and switched off in this workspace">disabled in this workspace</Pill> : null}
            {x.error ? (
              <Pill variant="bad" title={x.error}>
                does not run
              </Pill>
            ) : null}
          </div>
          <div className="flex flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
            {[
              x.author ? <span key="author">By {x.author}</span> : null,
              x.version ? <span key="version">{x.standard ? `Part of CIMlens ${x.version}` : `Version ${x.version}`}</span> : null,
              x.updated > 0 ? <span key="updated">Updated {day(x.updated)}</span> : null,
              x.website ? (
                <span key="site" className="cursor-pointer text-foreground hover:underline" title={x.website} onClick={() => invoke("plugin_site", { id: x.id }).catch((e) => setError(String(e)))}>
                  {host(x.website)}
                </span>
              ) : null,
            ]
              .filter(Boolean)
              .flatMap((part, i) => (i === 0 ? [part] : [<span key={`dot${i}`}>·</span>, part]))}
          </div>
          <div className="truncate text-xs text-muted-foreground">{brings(x)}</div>
          {x.error ? <div className="text-xs break-words text-destructive select-text">{x.error}</div> : null}
          {!x.standard && (reach(x.asks).length > 0 || x.ui) ? (
            <div className="truncate text-xs text-muted-foreground">{[...reach(x.asks), ...(x.ui ? ["Its user interface runs in the window"] : [])].join(" · ")}</div>
          ) : null}
        </div>
        <div className="flex flex-none items-center gap-1.5 pt-0.5">
          {x.settings && props.onSettings ? (
            <Button variant="outline" size="sm" onClick={() => props.onSettings!(x.settings!)}>
              Settings
            </Button>
          ) : null}
          {!x.standard ? (
            <>
              <Hint text="Put another version in its place, from a plugin file. What the file is shows first.">
                <Button variant="outline" size="sm" disabled={busy !== ""} onClick={pick}>
                  Update…
                </Button>
              </Hint>
              <Hint text={x.enabled ? "Switch it off in this workspace. It stays installed, and other workspaces keep it as they have it." : "Switch it on in this workspace."}>
                <Button variant="outline" size="sm" disabled={busy !== ""} onClick={() => run(x.id, "plugin_enable", { id: x.id, on: !x.enabled })}>
                  {x.enabled ? "Disable" : "Enable"}
                </Button>
              </Hint>
              <Hint text="Delete the plugin from this computer, for every workspace. It can be installed again from its file.">
                <Button variant="outline" size="sm" className="text-destructive" disabled={busy !== ""} onClick={() => drop(x)}>
                  Uninstall…
                </Button>
              </Hint>
            </>
          ) : null}
        </div>
      </div>
    );
  };

  const group = (p: { title: string; note: string; rows: Plugin[]; action?: ReactNode; empty?: string }) => (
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

  const ask = (a: { path: string; plugin: Plugin }) => {
    const x = a.plugin;
    const reaches = reach(x.asks);
    return (
      <section className="mb-[18px] rounded-lg border border-primary px-4 py-3.5">
        <h3 className="mb-0.5 font-semibold">
          {x.replaces !== null ? "Update" : "Install"} {x.title} {x.version}?
        </h3>
        <p className="mb-2 text-xs text-muted-foreground">{[x.author && `By ${x.author}`, x.replaces !== null && `replaces version ${x.replaces || "without a number"}`].filter(Boolean).join(" · ")}</p>
        {x.description ? <p className="mb-2">{x.description}</p> : null}
        <ul className="mb-3 list-disc pl-[18px] [&>li]:my-[3px]">
          <li>{brings(x)}.</li>
          {reaches.length > 0 ? reaches.map((line, i) => <li key={i}>{line}.</li>) : <li>Runs sealed off: it sees the model it is given, and no files, no network and nothing else of this computer.</li>}
          {reaches.length > 0 ? <li>Beyond that it sees the model it is given and nothing else of this computer.</li> : null}
          {x.ui ? <li className="text-destructive">Its user interface is code that runs in the window and can do whatever the window can, with any model you open. Install it only if you trust where it comes from.</li> : null}
        </ul>
        <div className="flex justify-end gap-2">
          <Button variant="outline" disabled={busy !== ""} onClick={() => setAsked(null)}>
            Cancel
          </Button>
          <Button disabled={busy !== ""} onClick={() => run("install", "plugin_install", { path: a.path })}>
            {busy === "install" ? "Installing…" : x.replaces !== null ? "Update" : "Install"}
          </Button>
        </div>
      </section>
    );
  };

  return (
    <Dialog
      title={props.nav ? "Settings" : "Plugins"}
      nav={props.nav}
      // The settings keep their height from part to part, so the switch stays where it was clicked.
      className={cn(props.nav && "h-[min(560px,76vh)]")}
      onClose={props.onClose}
      note="Enabling and disabling is for this workspace and takes effect at once."
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogBody className="flex-1 pb-1">
        {asked ? ask(asked) : null}
        {group({
          title: "Installed",
          note: "Plugins added from files, on this computer. Each runs in a sandbox and reaches only what it was granted when it was installed. Which of them run is the workspace's to say, and saved with it.",
          rows: rows.filter((x) => !x.standard),
          empty: "None yet. A plugin comes as a .cimlensplugin file.",
          action: (
            <Button variant="outline" className="flex-none" onClick={pick} disabled={busy !== ""}>
              {busy === "inspect" ? "Reading…" : "Install from file…"}
            </Button>
          ),
        })}
        {group({ title: "Part of CIMlens", note: "What CIMlens itself does by way of plugins. Always there.", rows: rows.filter((x) => x.standard) })}
      </DialogBody>
    </Dialog>
  );
}
