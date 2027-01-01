import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { Button } from "@/components/ui/button";
import icon from "../src-tauri/icons/128x128@2x.png";
// The maker's logo as markup, so that its lettering takes the colour of the text around it.
import makerLogo from "./kickstage-logo.svg?raw";

export type Found = { version: string; notes: string };
type Info = { name: string; version: string; maker: string; legal: string; site: string; auto: boolean; found: Found | null; ready: boolean };

/**
 * What the app is, who made it, and whether there is a newer one. A new version is
 * downloaded on request and put in place by a restart; nothing is replaced before.
 */
export default function About(props: { onClose: () => void; /** Look for a new version right away. */ look?: boolean }) {
  const [info, setInfo] = useState<Info | null>(null);
  /** What the update part is busy with, if anything. */
  const [busy, setBusy] = useState<"" | "look" | "download">("");
  /** A look was taken since the dialog opened: "up to date" is only said after one. */
  const [looked, setLooked] = useState(false);
  const [error, setError] = useState("");

  const read = async () => setInfo(await invoke<Info>("about"));
  const run = async (what: "look" | "download") => {
    setBusy(what);
    setError("");
    try {
      await invoke(what === "look" ? "update_check" : "update_download");
      if (what === "look") setLooked(true);
    } catch (e) {
      setError(String(e));
    }
    await read();
    setBusy("");
  };
  useEffect(() => {
    let live = true;
    (async () => {
      await read();
      // Not for a mount that was taken back at once: one look, not two.
      if (live && props.look) run("look");
    })();
    return () => {
      live = false;
    };
    // Once, when the dialog opens.
  }, []);

  if (!info) return null;
  const i = info;

  const status = (() => {
    if (busy === "look") return "Looking for a new version…";
    if (busy === "download") return `Downloading version ${i.found!.version}…`;
    if (i.ready) return `Version ${i.found!.version} is downloaded. It replaces this one when ${i.name} restarts.`;
    if (i.found) return `Version ${i.found.version} is available.`;
    return looked && !error ? `${i.name} is up to date.` : "";
  })();

  return (
    <Dialog
      title={`About ${i.name}`}
      className="w-[min(520px,92vw)]"
      onClose={props.onClose}
      actions={
        !i.ready ? (
          <Button variant="outline" disabled={!!busy} onClick={() => run("look")}>
            Check for updates
          </Button>
        ) : null
      }
      primary={
        i.ready ? (
          <Button onClick={() => invoke("update_restart")}>Restart and Update</Button>
        ) : i.found ? (
          <Button disabled={!!busy} onClick={() => run("download")}>
            Download update
          </Button>
        ) : null
      }
    >
      <DialogBody className="flex gap-[18px] pt-4">
        <img className="size-[72px] flex-none" src={icon} alt="" />
        <div className="min-w-0 flex-1 [&_p]:mt-2.5 [&_p]:mb-0">
          <div className="text-base font-semibold">{i.name}</div>
          <div className="text-muted-foreground">Version {i.version}</div>
          <p>Desktop browser for CGMES models.</p>
          <p>
            <span className="text-xs text-muted-foreground">Made by</span>
            <br />
            <a
              className="mt-1 mb-0.5 inline-block cursor-pointer text-foreground hover:opacity-80 [&_svg]:block [&_svg]:h-[26px] [&_svg]:w-auto"
              href={i.site}
              title={i.site}
              aria-label={i.maker}
              onClick={(e) => (e.preventDefault(), invoke("open_site"))}
              dangerouslySetInnerHTML={{ __html: makerLogo }}
            />
            <br />
            <span className="text-xs text-muted-foreground">
              © {new Date().getFullYear()} {i.legal} Released under the MIT licence.
            </span>
          </p>
          {status ? <p className="font-semibold">{status}</p> : null}
          {i.found?.notes && !busy ? <pre className="mt-1.5 mb-0 max-h-[120px] overflow-auto font-sans text-xs whitespace-pre-wrap select-text">{i.found.notes}</pre> : null}
          {error ? <DialogError className="mx-0 mt-1">{error}</DialogError> : null}
        </div>
      </DialogBody>
    </Dialog>
  );
}
