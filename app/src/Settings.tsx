import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { item } from "@/components/bits";
import { Segmented, type Segment } from "@/components/segmented";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";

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

type Server = { enabled: boolean; changes: boolean; port: number; running: boolean; address: string; token: string; error: string };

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

/**
 * The MCP server: whether AI clients on this computer may read the model of the window in front, and
 * whether they may change it. Off until switched on; a client is let in by the token shown here.
 */
export function Mcp(props: { nav: ReactNode; onClose: () => void }) {
  const [server, setServer] = useState<Server | null>(null);
  const [error, setError] = useState("");
  const [bare, setBare] = useState(false);
  useEffect(() => {
    invoke<Server>("mcp_status").then(setServer);
  }, []);
  const change = (args: { enabled?: boolean; changes?: boolean }) =>
    invoke<Server>("mcp_set", args)
      .then((now) => (setServer(now), setError("")))
      .catch((e) => setError(String(e)));
  const hidden = (text: string) => (server && !bare ? text.replaceAll(server.token, "••••••••") : text);
  const command = server ? `claude mcp add --transport http cimlens ${server.address} --header "Authorization: Bearer ${server.token}"` : "";
  const config = server ? JSON.stringify({ mcpServers: { cimlens: { type: "http", url: server.address, headers: { Authorization: `Bearer ${server.token}` } } } }, null, 2) : "";
  return (
    <Dialog
      title="Settings"
      nav={props.nav}
      className="h-[min(560px,76vh)]"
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
              AI clients that speak the Model Context Protocol, such as Claude, can work with the model of the window in front: its data, its problems, the schema and the studio.
            </p>
            <label className={item()}>
              <Checkbox checked={server.enabled} onCheckedChange={(on) => change({ enabled: on === true })} />
              Run the MCP server
            </label>
            <label className={item()}>
              <Checkbox checked={server.changes} onCheckedChange={(on) => change({ changes: on === true })} />
              Clients may change the model and the studio, and write exports
            </label>
            <p className="mt-0.5 mb-1.5 text-xs text-muted-foreground">
              Without that, clients only read and run rule sets. A change a client makes shows in the window and is undone there like one of your own; nothing is written to a file unless a client exports.
            </p>
            {server.error ? <DialogError className="mx-0 mt-1">{server.error}</DialogError> : null}
            {error ? <DialogError className="mx-0 mt-1">{error}</DialogError> : null}
            {server.running ? (
              <>
                <Copied label="Claude Code: run this once in a terminal" text={command} shown={hidden(command)} />
                <Copied label="Other clients: the server as their configuration takes it" text={config} shown={hidden(config)} />
                <p className="mt-2 mb-1.5 text-xs text-muted-foreground">The token lets a client in. Whoever has it and can reach this computer's own ports can read what you have open, so keep it to the clients you set up.</p>
              </>
            ) : null}
          </>
        ) : null}
      </DialogBody>
    </Dialog>
  );
}
