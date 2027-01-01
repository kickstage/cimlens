import { useState } from "react";
import Dialog, { DialogBody } from "./Dialog";
import { Button } from "@/components/ui/button";

type Token = { kind: "tag" | "attr" | "value" | "punct" | "comment" | "text"; text: string };

/** Split XML into the pieces that are coloured apart. It need not be well-formed: what is not understood stays plain text. */
const tokens = (xml: string): Token[] => {
  const out: Token[] = [];
  for (const [piece] of xml.matchAll(/<!--[\s\S]*?-->|<\?[\s\S]*?\?>|<[^<>]*>|[^<]+|</g)) {
    if (piece.startsWith("<!--") || piece.startsWith("<?")) {
      out.push({ kind: "comment", text: piece });
      continue;
    }
    const tag = /^(<\/?)([^\s/>]+)([\s\S]*?)(\/?>)$/.exec(piece);
    if (!tag) {
      out.push({ kind: "text", text: piece });
      continue;
    }
    out.push({ kind: "punct", text: tag[1] }, { kind: "tag", text: tag[2] });
    let rest = tag[3];
    for (const [whole, space, name, value] of tag[3].matchAll(/(\s+)([^\s=]+)=("[^"]*"|'[^']*')/g)) {
      out.push({ kind: "text", text: space }, { kind: "attr", text: name }, { kind: "punct", text: "=" }, { kind: "value", text: value });
      rest = rest.replace(whole, "");
    }
    if (rest) out.push({ kind: "text", text: rest });
    out.push({ kind: "punct", text: tag[4] });
  }
  return out;
};

const COLOUR = { tag: "text-x-tag", attr: "text-x-attr", value: "text-x-value", punct: "text-muted-foreground", comment: "text-muted-foreground" };

/** XML with its tags, attributes and values coloured. */
export function Xml(props: { text: string }) {
  return (
    <pre className="mt-1 mb-0 cursor-auto overflow-auto rounded-md border bg-muted px-2.5 py-2 font-mono text-[12px] leading-[1.45] whitespace-pre select-text">
      {tokens(props.text).map((t, i) =>
        t.kind === "text" ? (
          t.text
        ) : (
          <span key={i} className={COLOUR[t.kind]}>
            {t.text}
          </span>
        ),
      )}
    </pre>
  );
}

export type XmlFile = { file: string; text: string };

/** An object as its files write it: one element per file it appears in. */
export default function XmlDialog(props: { label: string; tag: string; files: XmlFile[]; onClose: () => void }) {
  const [copied, setCopied] = useState("");
  const copy = (what: string, text: string) => {
    navigator.clipboard.writeText(text);
    setCopied(what);
  };
  return (
    <Dialog
      title={props.label}
      subtitle={
        <>
          {props.tag} · as written in {props.files.length} {props.files.length === 1 ? "file" : "files"}
        </>
      }
      size="wide"
      onClose={props.onClose}
      actions={
        props.files.length > 1 ? (
          <Button variant="outline" onClick={() => copy("all", props.files.map((f) => `<!-- ${f.file} -->\n${f.text}`).join("\n\n"))}>
            {copied === "all" ? "Copied" : "Copy all"}
          </Button>
        ) : null
      }
    >
      <DialogBody>
        {props.files.length === 0 ? <p className="my-3 text-muted-foreground">No file has an element for this object.</p> : null}
        {props.files.map((f) => (
          <div key={f.file}>
            <h3 className="mt-3.5 mb-0 flex items-center font-semibold select-text">
              {f.file}
              <span className="flex-1" />
              <Button variant="outline" size="xs" className="font-normal" onClick={() => copy(f.file, f.text)}>
                {copied === f.file ? "Copied" : "Copy"}
              </Button>
            </h3>
            <Xml text={f.text} />
          </div>
        ))}
      </DialogBody>
    </Dialog>
  );
}
