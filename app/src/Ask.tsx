import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useState, type ReactNode } from "react";
import Dialog, { DialogError, DialogForm } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useWindowEvent } from "@/lib/hooks";

/** One value that is asked for before something can be done: a host, a name, a password, a file. */
export type Param = {
  key: string;
  label: string;
  kind: { type: "text" | "secret" | "folder" } | { type: "choice" | "file"; options: string[] };
  default: string;
  required: boolean;
};

/** A choice may be the empty one, which the list of choices cannot carry as it is. */
const NONE = "__none";

/**
 * The form that asks for what a data source, an export, a check or a command needs to know
 * before it starts. `values` are those of an earlier time; secrets are not among them and are
 * entered each time. A failure of `onSubmit` stays with the form.
 */
export default function Ask(props: {
  title: ReactNode;
  params: Param[];
  values?: Record<string, string>;
  /** What the button that starts it is called. */
  action: string;
  /** Said under the form while nothing runs. */
  note?: string;
  /** The event that carries a line about the step at work. */
  progress: string;
  onClose: () => void;
  onSubmit: (values: Record<string, string>) => Promise<void>;
}) {
  const [values, setValues] = useState<Record<string, string>>(() => Object.fromEntries(props.params.map((p) => [p.key, props.values?.[p.key] ?? p.default])));
  const [busy, setBusy] = useState(false);
  const [step, setStep] = useState("");
  const [error, setError] = useState("");
  const ready = props.params.every((p) => !p.required || (values[p.key] ?? "").trim());

  useWindowEvent<string>(props.progress, setStep);

  const go = async () => {
    if (busy || !ready) return;
    setBusy(true);
    setError("");
    setStep("");
    try {
      await props.onSubmit(values);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const set = (key: string, value: string) => setValues((v) => ({ ...v, [key]: value }));
  // The field the dialog opened with: it does not move as the fields are filled in.
  const [first] = useState(() => props.params.find((p) => !(props.values?.[p.key] ?? p.default))?.key ?? props.params[0]?.key);

  /** Let the user point at the file or folder a parameter asks for. */
  const browse = async (p: Param) => {
    const extensions = p.kind.type === "file" ? p.kind.options : [];
    const picked = await openDialog({ directory: p.kind.type === "folder", title: p.label, filters: extensions.length ? [{ name: p.label, extensions }] : undefined });
    if (typeof picked === "string") set(p.key, picked);
  };

  return (
    <Dialog
      title={props.title}
      size="form"
      onClose={() => !busy && props.onClose()}
      dismiss="Cancel"
      note={busy ? step || "Working…" : props.note}
      primary={
        <Button disabled={busy || !ready} onClick={go}>
          {props.action}
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        {props.params.map((p) => (
          // A label and its field are two cells of the grid.
          <div key={p.key} className="contents">
            <Label htmlFor={`ask-${p.key}`} className="font-normal text-muted-foreground">
              {p.label}
            </Label>
            {p.kind.type === "choice" ? (
              <Select value={values[p.key] || NONE} disabled={busy} onValueChange={(v) => set(p.key, v === NONE ? "" : v)}>
                <SelectTrigger id={`ask-${p.key}`} className="w-full min-w-0">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {p.kind.options.map((o) => (
                    <SelectItem key={o} value={o || NONE}>
                      {o}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : (
              <span className="flex min-w-0 gap-1.5">
                <Input
                  id={`ask-${p.key}`}
                  className="flex-1"
                  type={p.kind.type === "secret" ? "password" : "text"}
                  value={values[p.key] ?? ""}
                  spellCheck={false}
                  autoComplete="off"
                  disabled={busy}
                  autoFocus={p.key === first}
                  onChange={(e) => set(p.key, e.currentTarget.value)}
                  onKeyDown={(e) => e.key === "Enter" && go()}
                />
                {p.kind.type === "file" || p.kind.type === "folder" ? (
                  <Button variant="outline" disabled={busy} onClick={() => browse(p)}>
                    Browse…
                  </Button>
                ) : null}
              </span>
            )}
          </div>
        ))}
      </DialogForm>
    </Dialog>
  );
}
