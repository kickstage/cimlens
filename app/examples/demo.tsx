/**
 * The user interface the example plugin (`examples/plugin-demo`) brings along: a section on the page of every object
 * that says how many others refer to it, asked of the plugin's backend (`Plugin::call`),
 * and a dialog of its own for the Rename command in place of the form CIMlens would show.
 *
 * A build with this plugin starts CIMlens with it: `start({ extensions: [demo] })`.
 */
import { useEffect, useRef, useState } from "react";
import { Button, Dialog, DialogError, DialogForm, Input, Label, type Extension, type Host, type ObjectInfo } from "../plugin-kit";

function Referrers(props: { host: Host; object: ObjectInfo }) {
  const [said, setSaid] = useState<{ count: number } | null>(null);
  useEffect(() => {
    let live = true;
    setSaid(null);
    props.host.call<{ count: number }>("referrers").then((answer) => live && setSaid(answer));
    return () => {
      live = false;
    };
  }, [props.host, props.object.id]);
  return <p className="text-muted-foreground">{!said ? "Counting…" : said.count === 1 ? "One object refers to this one." : `${said.count.toLocaleString()} objects refer to this one.`}</p>;
}

function Rename(props: { host: Host; object: ObjectInfo | null }) {
  const [name, setName] = useState(props.object?.label ?? "");
  const [error, setError] = useState("");
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  const go = () =>
    props.host
      .run("rename", { name })
      .then(props.host.close)
      .catch((e) => setError(String(e)));
  return (
    <Dialog
      title={`Rename ${props.object?.class ?? "object"}`}
      size="form"
      onClose={props.host.close}
      dismiss="Cancel"
      note="The name changes in the model. Undo takes it back."
      primary={
        <Button disabled={!name.trim() || name === props.object?.label} onClick={go}>
          Rename
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        <Label htmlFor="demo-rename">Name</Label>
        <Input id="demo-rename" ref={field} value={name} spellCheck={false} onChange={(e) => setName(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
      </DialogForm>
    </Dialog>
  );
}

const demo: Extension = {
  plugin: "demo",
  dialogs: { rename: Rename },
  panels: [{ title: "Demo: referrers", component: Referrers }],
};

export default demo;
