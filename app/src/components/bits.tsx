import { ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";

const PILL = {
  default: "border-border text-muted-foreground",
  /** One's own: what a project of the studio defines. */
  own: "border-own bg-own-tint text-own",
  update: "border-destructive text-destructive",
  bad: "border-destructive text-destructive",
  used: "border-primary text-primary",
};

/** A short name beside what it says something about: the profile of a file, the state of a package. */
export function Pill({ variant = "default", className, ...props }: React.ComponentProps<"span"> & { variant?: keyof typeof PILL }) {
  return <span className={cn("mr-1.5 inline-block rounded border px-[5px] align-[1px] text-xs leading-[14px] font-semibold", PILL[variant], className)} {...props} />;
}

/** The class of an object, or the kind of a definition. `own`: defined by a project of the studio. */
export function ClassBadge({ own, link, className, ...props }: React.ComponentProps<"span"> & { own?: boolean; link?: boolean }) {
  return <span className={cn("rounded px-[7px] py-px font-semibold", own ? "bg-own-tint text-own" : "bg-selected text-primary", link && "cursor-pointer hover:underline", className)} {...props} />;
}

const LEVEL = { error: "bg-destructive", warning: "bg-warning", info: "bg-[#5b8def]" };

/** How bad a finding is, as a dot. */
export function Level({ level, className, ...props }: React.ComponentProps<"span"> & { level: string }) {
  return <span className={cn("mr-1.5 inline-block size-2 flex-none rounded-full", LEVEL[level as keyof typeof LEVEL] ?? LEVEL.error, className)} {...props} />;
}

/** What folds open has one marker: a chevron that turns down. `leaf` keeps the room and shows nothing. */
export function Twisty({ open, leaf, className }: { open?: boolean; leaf?: boolean; className?: string }) {
  return (
    <span className={cn("inline-flex w-4 flex-none items-center justify-center self-stretch text-muted-foreground", className)}>
      {leaf ? null : <ChevronRight className={cn("size-3 transition-transform", open && "rotate-90")} />}
    </span>
  );
}

/** A row to pick in a list of a dialog: the same height, hover and selection in all of them. */
export const item = (on = false) => cn("flex min-h-(--row) cursor-pointer items-center gap-2 rounded px-2 whitespace-nowrap hover:bg-accent", on && "bg-selected hover:bg-selected");

/** "IdentifiedObject.name" reads better with the owning class dimmed. */
export function PropName({ name }: { name: string }) {
  const dot = name.indexOf(".");
  return dot < 0 ? (
    <>{name}</>
  ) : (
    <>
      <span className="text-muted-foreground group-hover/link:text-inherit">{name.slice(0, dot + 1)}</span>
      {name.slice(dot + 1)}
    </>
  );
}
