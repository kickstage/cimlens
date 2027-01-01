/** Whether AI clients of the MCP server may work with the data of this window: the question, and where the answer shows. */

import Dialog, { DialogBody } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { useApp } from "./state";

/** What holds whatever the user answers. */
const ALWAYS = "Either way, clients can read the standards and your profiles, work in the Studio, and hand you queries to run yourself.";

/**
 * Asked the first time a client wants the data of a workspace; the client's call waits for the answer.
 * Closing it any other way than by allowing keeps the data back.
 */
export function AskSharing() {
  const untitled = useApp((st) => st.ws?.untitled ?? true);
  return (
    <Dialog
      title="Let AI clients work with this model?"
      size="form"
      dismiss="Don't allow"
      onClose={() => app.share(false)}
      note={untitled ? "Your answer holds until this window is closed." : "Your answer is kept with the workspace."}
      primary={<Button onClick={() => app.share(true)}>Allow for this workspace</Button>}
    >
      <DialogBody className="select-text">
        <p>An AI client connected to the MCP server wants to read the data of this model.</p>
        <p className="my-2">
          <b>What it reads is sent to whoever runs the AI model behind it.</b> Don't allow it for data that must not leave this computer.
        </p>
        <p className="my-2">If you allow it, clients read the objects and values of this workspace, run queries, rule sets and exports, and change the model. Changes show in this window and can be undone.</p>
        <p className="mt-2 mb-0 text-xs text-muted-foreground">{ALWAYS} You can change your answer in the status bar.</p>
      </DialogBody>
    </Dialog>
  );
}

const STATES = {
  yes: ["AI clients can work with this model", "Clients of the MCP server read the data of this workspace, run queries, rule sets and exports, and change the model. What they read is sent to whoever runs the AI model behind them."],
  no: ["Model kept from AI clients", "Clients of the MCP server see nothing of this workspace's data."],
  open: ["AI clients ask before reading", "No client has asked for the data of this workspace yet. The first that does makes CIMlens ask you, and waits for your answer."],
} as const;

/** The state in words, and the buttons that change it. */
export function SharingChoice(props: { className?: string }) {
  const shared = useApp((st) => st.sharing?.shared ?? null);
  const [, says] = STATES[shared === null ? "open" : shared ? "yes" : "no"];
  return (
    <div className={props.className}>
      <p className="m-0">{says}</p>
      <div className="mt-2 flex gap-1.5">
        {shared !== true ? (
          <Button variant="outline" size="sm" onClick={() => app.share(true)}>
            Allow
          </Button>
        ) : null}
        {shared !== false ? (
          <Button variant="outline" size="sm" onClick={() => app.share(false)}>
            {shared ? "Stop sharing" : "Don't allow"}
          </Button>
        ) : null}
        {shared !== null ? (
          <Button variant="outline" size="sm" title="The next client that wants the data makes CIMlens ask you again" onClick={() => app.share(null)}>
            Ask me again
          </Button>
        ) : null}
      </div>
    </div>
  );
}

/** In the status bar while the server runs and a model is open, so that what clients get is never a surprise. */
export function SharingStatus() {
  const shared = useApp((st) => st.sharing?.shared ?? null);
  const [text] = STATES[shared === null ? "open" : shared ? "yes" : "no"];
  return (
    <Popover>
      <PopoverTrigger asChild>
        <span className={cn("cursor-pointer hover:underline", shared ? "text-foreground" : undefined)} title="What AI clients of the MCP server get of this model. Click to change.">
          {text}
        </span>
      </PopoverTrigger>
      <PopoverContent side="top" align="start" className="w-[340px] p-3 text-xs">
        <SharingChoice />
        <p className="mt-2 mb-0 text-muted-foreground">{ALWAYS}</p>
      </PopoverContent>
    </Popover>
  );
}
