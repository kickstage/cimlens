import type { ComponentType } from "react";
import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { Param } from "./Ask";
import Dialog, { DialogBody } from "./Dialog";
import { cn } from "@/lib/utils";

/** One thing a plugin brought besides data sources: an export, a check or a command. */
export type Entry = {
  kind: "exporter" | "check" | "command";
  /** The plugin's id and the entry's own, as `plugin/id`. */
  key: string;
  title: string;
  params: Param[];
  menu: string;
  needs: "model" | "object";
  /** Part of CIMlens itself, which has a place for it already. */
  standard: boolean;
};
export type Listed = { plugins: { id: string; title: string }[]; entries: Entry[]; /** What files may end in for a plugin's format to read them. */ extensions: string[] };

type Report = { statements: number; applied: number; unchanged: number; conflicts: string[]; skipped: string[]; skipped_total: number };
type Table = { columns: string[]; rows: string[][]; res: (number | null)[] };
/** What running a command did. */
export type Done = { message: string | null; table: Table | null; reveal: number | null; changes: Report | null };
/** What a check came to: `notes` is what it left to be read, `stopped` that the user ended it early. */
export type Checked = { findings: number; validation: unknown; notes: string[]; stopped: boolean; seconds: number };

/** The object on show, as an extension is told about it. */
export type ObjectInfo = { id: string; label: string; class: string };

/** What an extension's own components can ask of the window they are in. */
export type Host = {
  /** Put a question to the plugin's backend (`Plugin::call`). */
  call: <T = unknown>(method: string, payload?: unknown) => Promise<T>;
  /** Run one of the plugin's entries by its own id, with the values its parameters ask for. */
  run: (id: string, values?: Record<string, string>) => Promise<void>;
  /** Show the object with this identifier. */
  goTo: (id: string) => Promise<void>;
  /** Close the dialog the component is in. */
  close: () => void;
  /** Show the object the window numbers `res`, as the plugin's backend named it. Such numbers hold while `model` stays what it is. */
  select: (res: number) => void;
  /** The menu of that object, at the pointer. Asked for on a page of the plugin, it leaves out what leads to where one is. */
  menu: (res: number) => void;
  /** Go to the page `page` of the plugin, showing `state`: a step of the tab's history like any other. */
  show: (page: string, state?: unknown) => void;
  /** Ask where to keep a file and write there what `text` gives then; nothing is written where it gives null or the user backs out. */
  save: (file: { title: string; name: string; kind: string; extension: string }, text: () => string | null) => Promise<void>;
  /** A number that changes whenever another model is loaded or the loaded one changes shape: what was asked for one is stale for the next. */
  model: () => number;
  /** Show what the standard says about the class or attribute `iri`; nothing happens where no standard is loaded. */
  define: (iri: string) => void;
  /** Ask where the plugin's backend is to write something called `name`; the model's own name goes in front. Null where the user backs out. */
  place: (ask: { title: string; name: string }) => Promise<string | null>;
};

/** What a page of a plugin is drawn with: what it was opened to show, and the model's number as `Host.model` gives it. */
export type PageProps = { host: Host; state: unknown; model: number };
/** A place an object can be pointed out at on a page: what the place is called, and what the page shows there. */
export type Place = { name: string; note?: string; state: unknown };
/** An object as the window numbers it, with the objects that contain it, outermost first. */
export type Located = { res: number; path: number[] };
/** A view of the model that fills the window, reached from the bar at the top. */
export type PageOf = {
  id: string;
  title: string;
  /** What the button that leads to it says on pointing. */
  hint?: string;
  /** Whether the loaded model has anything for the page; without this it is always offered. Asked again when the model changes. */
  offered?: (host: Host) => Promise<boolean>;
  /** What a tab is called that shows the page with `state`, where the title is not it. */
  name?: (state: unknown) => string | undefined;
  /** The way from an object to the page: offered on the object's own page and in its menu. */
  place?: {
    /** As a menu says it ("Show on Map") and as a button does ("Show on map"). */
    title: string;
    button: string;
    hint: string;
    /** Where the object can be pointed out. `on` is given when asked on this very page, with what it shows. */
    find: (host: Host, object: Located, on?: { state: unknown }) => Promise<Place[]>;
  };
  component: ComponentType<PageProps>;
};

/**
 * The user interface a plugin brings along. An installed plugin has it as a module of its package whose default
 * export is one of these; a build with plugins compiled in starts CIMlens with theirs (`start({ extensions })`).
 * What they show is theirs, and they reach their backend through `host`.
 */
export type Extension = {
  /** The id of the plugin it belongs to. */
  plugin: string;
  /** By entry id: a dialog of its own in place of the form that asks for the entry's parameters. */
  dialogs?: Record<string, ComponentType<{ host: Host; object: ObjectInfo | null }>>;
  /** Views of the model of the plugin's own, each a page that fills the window. */
  pages?: PageOf[];
  /**
   * Sections on the page of an object, after what the model says about it. One without a title draws its own
   * heading, and can leave the page as it is where it has nothing to say. `edits` counts the changes made to the model.
   */
  panels?: { title?: string; when?: (object: ObjectInfo) => boolean; component: ComponentType<{ host: Host; object: ObjectInfo; edits: number }> }[];
};

/**
 * What the plugins that are part of CIMlens bring to the window: each has it in its own folder, as `ui/index.tsx`.
 * These say what there is; what draws it is fetched by each when it is first shown.
 */
const own = Object.values(import.meta.glob<Extension>("../../plugins/*/ui/index.tsx", { eager: true, import: "default" }));

/** Those the build came with, and those of the installed plugins that run now. */
const useExtensions = create<{ compiled: Extension[]; loaded: Extension[] }>(() => ({ compiled: own, loaded: [] }));
/** Called once, before the window is drawn. */
export const setExtensions = (all: Extension[]) => useExtensions.setState({ compiled: [...own, ...all] });
/** The page a plugin brought, by `plugin/page`. */
export const pageOf = (key: string) => {
  const [plugin, id] = key.split(/\/(.*)/s);
  return allExtensions()
    .find((e) => e.plugin === plugin && e.pages?.some((p) => p.id === id))
    ?.pages?.find((p) => p.id === id);
};
export const allExtensions = () => {
  const { compiled, loaded } = useExtensions.getState();
  return [...compiled, ...loaded];
};
/** The same for a component, which is drawn again when plugins come and go. */
export const useAllExtensions = () => {
  const compiled = useExtensions((s) => s.compiled);
  const loaded = useExtensions((s) => s.loaded);
  return [...compiled, ...loaded];
};

/** Fetch the user interfaces of the installed plugins that run: at the start, and whenever the plugins change. */
export async function loadExtensions() {
  const uis = await invoke<{ plugin: string; url: string }[]>("plugin_uis");
  const found: Extension[] = [];
  for (const ui of uis) {
    try {
      const module = await import(/* @vite-ignore */ ui.url);
      // It speaks for the plugin it came with, whatever it says.
      if (module.default && typeof module.default === "object") found.push({ ...(module.default as Extension), plugin: ui.plugin });
    } catch (e) {
      console.error(`The user interface of the plugin ${ui.plugin} could not be loaded`, e);
    }
  }
  useExtensions.setState({ loaded: found });
}
/** The dialog an extension has for the entry `key`, if any. */
export const dialogFor = (key: string) => {
  const [plugin, id] = key.split(/\/(.*)/s);
  return allExtensions().find((e) => e.plugin === plugin && e.dialogs?.[id])?.dialogs?.[id];
};

/** What a command, an export or a check came to, for the user to read. */
export function Outcome(props: { title: string; done: Done; onClose: () => void; onGoTo: (res: number) => void }) {
  const { message, changes: r, table: t } = props.done;
  return (
    <Dialog title={props.title} size={t ? "wide" : "form"} onClose={props.onClose}>
      <DialogBody className="select-text [&_p]:my-2">
        {message ? message.split("\n").map((line, i) => <p key={i}>{line}</p>) : null}
        {r ? (
          <>
            <p>
              {r.applied.toLocaleString()} of {r.statements.toLocaleString()} changes made
              {r.unchanged > 0 ? `, ${r.unchanged.toLocaleString()} were in the model already` : ""}
              {r.skipped_total > 0 ? `, ${r.skipped_total.toLocaleString()} left out` : ""}. Undo takes them back as one step.
            </p>
            {r.conflicts.length + r.skipped.length > 0 ? (
              <ul className="list-disc pl-5 text-xs text-muted-foreground">
                {[...r.conflicts, ...r.skipped].map((line, i) => (
                  <li key={i}>{line}</li>
                ))}
              </ul>
            ) : null}
          </>
        ) : null}
        {t ? (
          <table className="w-full border-collapse text-left">
            <thead>
              <tr>
                {t.columns.map((c, i) => (
                  <th key={i} className="sticky top-0 border-b bg-background px-2 py-1 font-medium text-muted-foreground">
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {t.rows.map((row, i) => (
                <tr key={i} className={cn("border-b border-border/60", t.res[i] != null && "cursor-pointer hover:bg-accent")} onClick={() => t.res[i] != null && props.onGoTo(t.res[i]!)}>
                  {row.map((cell, j) => (
                    <td key={j} className="px-2 py-1 [overflow-wrap:anywhere]">
                      {cell}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        ) : null}
      </DialogBody>
    </Dialog>
  );
}
