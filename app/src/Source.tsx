import Ask, { type Param } from "./Ask";

export type { Param };
/** A place models come from besides files, with what it needs to know before it loads. */
export type DataSource = { id: string; title: string; params: Param[] };

/**
 * What a data source asks for before it loads a model. `values` are those of an earlier
 * load; secrets are not among them and are entered each time.
 */
export default function SourceDialog(props: { source: DataSource; values?: Record<string, string>; onClose: () => void; onOpen: (values: Record<string, string>) => Promise<void> }) {
  return (
    <Ask
      title={`Open from ${props.source.title}`}
      params={props.source.params}
      values={props.values}
      action="Open"
      note="The model is read once and never written back. A workspace keeps where it came from and what you change; Save Model As writes it as files."
      progress="source-progress"
      onClose={props.onClose}
      onSubmit={props.onOpen}
    />
  );
}
