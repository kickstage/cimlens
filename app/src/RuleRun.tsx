/** The dialog of a rule run: how far it is, and what it came to. */

import { useState } from "react";
import Dialog, { DialogBody } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import * as app from "./state";
import { clock, useApp } from "./state";

const FAILED = " could not be run: ";

/** A button that says for a moment that it copied. */
function Copy(props: { text: string; label?: string; small?: boolean }) {
  const [done, setDone] = useState(false);
  return (
    <Button
      variant="outline"
      size="sm"
      className={props.small ? "h-5 px-1.5 text-xs" : undefined}
      onClick={async () => {
        await navigator.clipboard.writeText(props.text);
        setDone(true);
        setTimeout(() => setDone(false), 1500);
      }}
    >
      {done ? "Copied" : (props.label ?? "Copy")}
    </Button>
  );
}

/**
 * Open from the start of a run. Hidden, the run goes on and the status bar has a line about it
 * that opens this again. What a file could not be run for is here in full, to read and to copy.
 */
export default function RuleRun() {
  const r = useApp((st) => st.ruleRun);
  const n = useApp((st) => st.ruleNote);
  const hide = () => app.setRuleRunDialog(false);

  if (r) {
    const p = r.progress;
    // The step is the rule file, and after a dot the rule with the most objects left.
    const [file, rule] = p ? p.step.split(" · ") : ["Reading the rule files…"];
    const share = p && p.of > 0 ? p.done / p.of : 0;
    return (
      <Dialog
        title="Running rules"
        size="form"
        onClose={hide}
        dismiss="Hide"
        note="Hidden, the run goes on; the status bar shows where it stands."
        actions={
          <Button variant="outline" onClick={app.stopRules} disabled={r.stopping} title="The findings of the files that are finished are kept">
            {r.stopping ? "Stopping…" : "Stop"}
          </Button>
        }
      >
        <DialogBody className="pt-3" role="status">
          <div className="flex items-baseline gap-2">
            <b className="min-w-0 truncate">{file}</b>
            <span className="flex-1" />
            <span className="flex-none tabular-nums text-muted-foreground">{clock(r.seconds)}</span>
          </div>
          <div className="mt-0.5 min-h-[1.4em] truncate text-muted-foreground">{rule ?? ""}</div>
          <Progress value={Math.max(share * 100, 1.5)} className="mt-2 h-1.5" />
          <div className="mt-1.5 flex gap-2 text-xs text-muted-foreground tabular-nums">
            {p ? (
              <>
                <span>
                  file {Math.min(p.done + 1, p.of)} of {p.of}
                </span>
                <span className="flex-1" />
                <span>{p.found.toLocaleString()} findings so far</span>
              </>
            ) : null}
          </div>
        </DialogBody>
      </Dialog>
    );
  }

  if (!n) return null;
  const failed = n.details.flatMap((line) => {
    const at = line.indexOf(FAILED);
    return at < 0 ? [] : [{ file: line.slice(0, at), why: line.slice(at + FAILED.length) }];
  });
  const others = n.details.filter((line) => !line.includes(FAILED));
  return (
    <Dialog
      title="Rule run"
      size={failed.length > 0 ? "default" : "form"}
      onClose={hide}
      actions={n.details.length > 0 ? <Copy text={[n.text, ...n.details].join("\n\n")} label="Copy report" /> : null}
      note="The findings are in the Problems list."
    >
      <DialogBody className="pt-3 select-text">
        <p className="m-0 font-medium">{n.text}</p>
        {failed.length > 0 ? (
          <>
            <h3 className="mt-3 mb-1 text-sm font-semibold text-destructive">{failed.length === 1 ? "1 rule file could not be run" : `${failed.length} rule files could not be run`}</h3>
            {failed.map((f, i) => (
              <div key={i} className="mt-2">
                <div className="mb-0.5 flex items-center gap-2">
                  <span className="font-medium">{f.file}</span>
                  <Copy text={`${f.file}\n${f.why}`} small />
                </div>
                <pre className="m-0 max-h-40 overflow-auto rounded border bg-muted/40 px-2 py-1 font-mono text-[12px] break-words whitespace-pre-wrap">{f.why}</pre>
              </div>
            ))}
          </>
        ) : null}
        {others.map((line, i) => (
          <p key={i} className="mt-3 mb-0 text-muted-foreground [overflow-wrap:anywhere]">
            {line}
          </p>
        ))}
      </DialogBody>
    </Dialog>
  );
}
