import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { item } from "@/components/bits";
import { cn } from "@/lib/utils";
import { Segmented, type Segment } from "@/components/segmented";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import * as app from "./state";
import { useApp } from "./state";
import type { Scope, Sharing } from "./state/types";

/** The parts of the settings: what CIMlens runs with whatever model is open. */
export type Section = "plugins" | "standards" | "mcp" | "updates";
const SECTIONS: Segment<Section>[] = [
  { value: "plugins", label: "Plugins" },
  { value: "standards", label: "Standards" },
  { value: "mcp", label: "MCP" },
  { value: "updates", label: "Updates" },
];

/** The switch between the parts of the settings; every part shows it beside the title. */
export function Sections(props: { at: Section; onPick: (section: Section) => void }) {
  return <Segmented className="ml-3" value={props.at} options={SECTIONS} onChange={props.onPick} />;
}

type Info = { name: string; version: string; auto: boolean };

/** Whether CIMlens looks for a newer version by itself. Looking now, and what was found, is the About dialog's. */
export function Updates(props: { nav: ReactNode; onClose: () => void; onLook: () => void }) {
  const [info, setInfo] = useState<Info | null>(null);
  const [error, setError] = useState("");
  const read = async () => setInfo(await invoke<Info>("about"));
  useEffect(() => {
    read();
  }, []);
  return (
    <Dialog
      title="Settings"
      nav={props.nav}
      className="h-[min(560px,76vh)]"
      onClose={props.onClose}
      actions={
        <Button variant="outline" onClick={props.onLook}>
          Check for updates…
        </Button>
      }
    >
      <DialogBody className="flex-1 pb-1">
        {info ? (
          <>
            <p className="mt-0.5 mb-1.5">
              This is {info.name} {info.version}.
            </p>
            <label className={item()}>
              <Checkbox
                checked={info.auto}
                onCheckedChange={async (on) => {
                  await invoke("update_auto", { on: on === true }).catch((err) => setError(String(err)));
                  read();
                }}
              />
              Look for a new version when {info.name} starts
            </label>
            <p className="mt-0.5 mb-1.5 text-xs text-muted-foreground">Looking sends the version in use and nothing about your models or this computer. A new version is downloaded only when you ask for it.</p>
            {error ? <DialogError className="mx-0 mt-1">{error}</DialogError> : null}
          </>
        ) : null}
      </DialogBody>
    </Dialog>
  );
}

type Server = { enabled: boolean; scopes: Scope[]; port: number; running: boolean; address: string; token: string; error: string };

/** One line a client is set up with, and a button that copies it. */
function Copied(props: { label: string; text: string; shown?: string }) {
  const [done, setDone] = useState(false);
  return (
    <div className="mt-2">
      <div className="mb-0.5 flex items-center gap-2 text-xs text-muted-foreground">
        {props.label}
        <Button
          variant="outline"
          size="sm"
          className="h-5 px-1.5 text-xs"
          onClick={async () => {
            await navigator.clipboard.writeText(props.text);
            setDone(true);
            setTimeout(() => setDone(false), 1500);
          }}
        >
          {done ? "Copied" : "Copy"}
        </Button>
      </div>
      <pre className="m-0 overflow-x-auto rounded border border-border bg-muted/40 px-2 py-1 font-mono text-[12px] whitespace-pre-wrap break-all select-text">{props.shown ?? props.text}</pre>
    </div>
  );
}

/** What clients may do, as the user picks it: each level holds the one before. */
const LEVELS: { id: string; label: string; says: string; scopes: Scope[] }[] = [
  {
    id: "standards",
    label: "Standards only",
    says: "Clients read the standards and your profiles, work in the studio, and hand you queries to run. They see nothing of the model you have open.",
    scopes: ["standards", "studio", "hand_over"],
  },
  {
    id: "read",
    label: "Read the model",
    says: "Clients also read the model: its objects and values, query results, problems and changes.",
    scopes: ["standards", "studio", "hand_over", "outline", "read"],
  },
  {
    id: "work",
    label: "Work on the model",
    says: "Clients also change the model, run rule sets and what plugins brought, and write exports.",
    scopes: ["standards", "studio", "hand_over", "outline", "read", "change", "run"],
  },
];

/** The single switches behind the levels. What needs another is switched with it by the server. */
const SWITCHES: { scope: Scope; label: string; data: boolean }[] = [
  { scope: "studio", label: "Change the studio: projects, classes, attributes", data: false },
  { scope: "hand_over", label: "Hand over queries for you to run", data: false },
  { scope: "outline", label: "See the model in outline: classes and counts, no names or values", data: true },
  { scope: "read", label: "Read the model's data", data: true },
  { scope: "change", label: "Change the model", data: true },
  { scope: "run", label: "Run rule sets and plugins, write exports", data: true },
];

const same = (a: Scope[], b: Scope[]) => a.length === b.length && b.every((s) => a.includes(s));

/**
 * The MCP server: what AI clients on this computer may do with the window in front. Off until switched
 * on, and then without sight of the model until the user says so; a client is let in by the token shown here.
 */
export function Mcp(props: { nav: ReactNode; onClose: () => void }) {
  const [server, setServer] = useState<Server | null>(null);
  const [error, setError] = useState("");
  const [bare, setBare] = useState(false);
  const [single, setSingle] = useState(false);
  const sharing = useApp((st) => st.sharing);
  useEffect(() => {
    invoke<Server>("mcp_status").then(setServer);
    void app.askSharing();
  }, []);
  const change = (args: { enabled?: boolean; scopes?: Scope[] }) =>
    invoke<Server>("mcp_set", args)
      .then((now) => (setServer(now), setError(""), void app.askSharing()))
      .catch((e) => setError(String(e)));
  const keep = (on: boolean) => invoke<Sharing>("mcp_private", { on }).then(() => app.askSharing());
  /** Switch one permission. What leans on one that goes off goes with it; what one needs is added by the server. */
  const flip = (scope: Scope, on: boolean) => {
    if (!server) return;
    const leaning: Scope[] = scope === "outline" ? ["read", "change", "run"] : scope === "read" ? ["change", "run"] : [];
    change({ scopes: on ? [...server.scopes, scope] : server.scopes.filter((s) => s !== scope && !leaning.includes(s)) });
  };
  const level = server ? LEVELS.find((l) => same(server.scopes, l.scopes)) : undefined;
  const hidden = (text: string) => (server && !bare ? text.replaceAll(server.token, "••••••••") : text);
  const command = server ? `claude mcp add --transport http cimlens ${server.address} --header "Authorization: Bearer ${server.token}"` : "";
  const config = server ? JSON.stringify({ mcpServers: { cimlens: { type: "http", url: server.address, headers: { Authorization: `Bearer ${server.token}` } } } }, null, 2) : "";
  return (
    <Dialog
      title="Settings"
      nav={props.nav}
      className="h-[min(640px,84vh)]"
      onClose={props.onClose}
      note={server?.running ? `Listening on this computer only, port ${server.port}.` : undefined}
      actions={
        server?.enabled ? (
          <>
            <Button variant="outline" onClick={() => setBare(!bare)}>
              {bare ? "Hide token" : "Show token"}
            </Button>
            <Button variant="outline" title="Clients that have the token of now are no longer let in" onClick={() => invoke<Server>("mcp_renew").then(setServer)}>
              New token
            </Button>
          </>
        ) : undefined
      }
    >
      <DialogBody className="flex-1 pb-1">
        {server ? (
          <>
            <p className="mt-0.5 mb-1.5">
              AI clients that speak the Model Context Protocol, such as Claude, can work with the window in front. You decide how much of it they get: what a client reads goes to whoever runs the model behind it.
            </p>
            <label className={item()}>
              <Checkbox checked={server.enabled} onCheckedChange={(on) => change({ enabled: on === true })} />
              Run the MCP server
            </label>
            <h3 className="mt-2.5 mb-1 text-xs font-semibold text-muted-foreground">What clients may do</h3>
            {LEVELS.map((l) => (
              <label key={l.id} className={cn(item(), "h-auto items-start py-1 whitespace-normal")}>
                <input type="radio" name="mcp-level" className="mt-[3px] accent-primary" checked={level?.id === l.id} onChange={() => change({ scopes: l.scopes })} />
                <span>
                  {l.label}
                  <span className="block text-xs text-muted-foreground">{l.says}</span>
                </span>
              </label>
            ))}
            <button type="button" className="mt-1 ml-2 cursor-pointer text-xs text-muted-foreground hover:underline" onClick={() => setSingle(!single)}>
              {single || !level ? "Each permission by itself" : "Choose each permission by itself…"}
            </button>
            {single || !level
              ? SWITCHES.map((x) => (
                  <label key={x.scope} className={item()}>
                    <Checkbox checked={server.scopes.includes(x.scope)} onCheckedChange={(on) => flip(x.scope, on === true)} />
                    {x.label}
                  </label>
                ))
              : null}
            <h3 className="mt-2.5 mb-1 text-xs font-semibold text-muted-foreground">This workspace</h3>
            <label className={item()}>
              <Checkbox checked={sharing?.private ?? false} onCheckedChange={(on) => keep(on === true)} />
              Never show the data of this workspace to AI clients
            </label>
            <p className="mt-0.5 mb-1.5 text-xs text-muted-foreground">
              Kept with the workspace, and stronger than the choice above: clients get the standards, the studio and queries handed over, and nothing of this model. A change a client makes shows in the window and is undone there like one
              of your own.
            </p>
            {server.error ? <DialogError className="mx-0 mt-1">{server.error}</DialogError> : null}
            {error ? <DialogError className="mx-0 mt-1">{error}</DialogError> : null}
            {server.running ? (
              <>
                <Copied label="Claude Code: run this once in a terminal" text={command} shown={hidden(command)} />
                <Copied label="Other clients: the server as their configuration takes it" text={config} shown={hidden(config)} />
                <p className="mt-2 mb-1.5 text-xs text-muted-foreground">The token lets a client in. Whoever has it and can reach this computer's own ports can do what is allowed above, so keep it to the clients you set up.</p>
              </>
            ) : null}
          </>
        ) : null}
      </DialogBody>
    </Dialog>
  );
}
