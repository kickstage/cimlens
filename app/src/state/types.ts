/** What the window is told about a model: the shapes of what the backend answers and of what the window keeps. */

import type { MouseEvent as ReactMouseEvent } from "react";
import type { TableInfo } from "../ClassTable";
import type { EditState } from "../Changes";
import type { Def } from "../Definition";

export type Profile = { name: string; bit: number; files: number };
export type Summary = {
  files: number;
  bytes: number;
  resources: number;
  properties: number;
  classes: number;
  dangling: number;
  hierarchy_roots: number;
  schema: string | null;
  schema_packages: string[];
  profiles: Profile[];
};
/** `replayed`: what came of making the workspace's changes on the model again, where it had some. */
export type Opened = { summary: Summary; load_ms: number; paths: string[]; replayed: { applied: number; conflicts: string[]; skipped: string[]; skipped_total: number } | null; origin: ModelOrigin | null };
/** Where a model that was not read from files came from. */
export type ModelOrigin = { source: string; title: string; notes: string[] };
export type Prop = {
  /** Where it takes one of a few values only: each by name and by what an edit sets. */
  choices: [string, string][];
  name: string;
  iri: string;
  kind: "literal" | "ref" | "enum" | "dangling";
  value: string;
  target: number | null;
  tag: string;
  dtype: string;
  unit: string;
  mult: string;
  doc: string;
  known: boolean;
  mismatch: boolean;
  prop: number;
  editable: boolean;
  raw: string;
  was: string | null;
};
export const UNEDITED: EditState = { changes: 0, can_undo: false, can_redo: false };
export type Missing = { name: string; iri: string; doc: string; kind: "literal" | "enum" | "ref"; choices: [string, string][]; dtype: string; unit: string; mult: string; required: boolean; assoc: boolean; profiles: string[] };
export type Problem = { level: "error" | "warning" | "info"; title: string; doc: string; subject: string; iri: string; message: string };
type RuleCount = { id: string; title: string; level: string; doc: string; count: number };
export type Validation = { errors: number; warnings: number; infos: number; from_rules: number; micros: number; schema: boolean; rules: RuleCount[] };
/** Where a long check stands, as the backend reports it: the step at work, of how many, and the findings so far. */
export type RuleProgress = { done: number; of: number; step: string; found: number };
export const allProblems = (v: Validation) => v.errors + v.warnings + v.infos;
export const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
export type Fragment = { file: string; profiles: string[]; class: string; props: Prop[] };
export type Ref = { res: number; label: string; tag: string };
export type Incoming = { name: string; total: number; items: Ref[] };
export type Detail = {
  res: number;
  id: string;
  label: string;
  class: string;
  class_iri: string;
  class_doc: string;
  class_known: boolean;
  contains: number;
  path: Ref[];
  fragments: Fragment[];
  incoming: Incoming[];
  missing: Missing[];
  implied_mrid: Missing | null;
  problems: Problem[];
};
export type ClassCount = { name: string; count: number };
/** Where a context menu was asked for. */
export type Origin = "list" | "page" | "plugin" | "query";
export type Stop = { res: number } | { iri: string } | { studio: true } | { table: string } | { /** A page a plugin brought, as `plugin/page`, and what it shows. */ page: string; state?: unknown } | { query: true };
/** Stops of the studio: a definition, or the project as a whole. The rest belongs to the data. */
export const studioStop = (stop: Stop) => "iri" in stop || "studio" in stop;
/** What the right pane shows: an object of the model, a definition from the standard, or one of the views. */
export type Page = { kind: "object"; detail: Detail } | { kind: "def"; iri: string; def: Def | null } | { kind: "studio" } | { kind: "table"; info: TableInfo } | { kind: "plugin"; key: string; state: unknown } | { kind: "query" };
/** A page tab that is not in front: where it stands in its own history, and what it is called. */
export type PageTab = { id: number; items: Stop[]; at: number; title: string; /** Given by the user; shown instead of the page's own name. */ name?: string };
export type SchemaChoice = { id: string; title: string; kind: string; state: string; namespace: string };
export type Sheet = { name: string; title: string; doc: string; uri: string; version: string };
/** A mouse event as a handler gets it, from React or from the window. */
export type Click = ReactMouseEvent | MouseEvent;

/** What an AI client of the MCP server may be let do. The first three show it nothing of the loaded model. */
export type Scope = "standards" | "studio" | "hand_over" | "outline" | "read" | "change" | "run";

/** How much of this window AI clients get to see: whether the server runs, whether the workspace keeps its data back, and what is left. */
export type Sharing = { running: boolean; private: boolean; scopes: Scope[] };
