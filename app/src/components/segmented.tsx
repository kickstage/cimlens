import type { ReactNode } from "react";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";

/** The look of one button of a group of which one, or some, are switched on. */
export const segment = (on: boolean) =>
  cn(
    "relative -ml-px inline-flex h-6 items-center justify-center border border-input bg-background px-2.5 text-sm whitespace-nowrap outline-none first:ml-0 first:rounded-l-md last:rounded-r-md",
    "hover:bg-accent focus-visible:z-10 focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-40",
    on && "z-[1] border-primary/45 bg-selected text-primary hover:bg-selected",
  );

export type Segment<T extends string> = { value: T; label: ReactNode; hint?: ReactNode; disabled?: boolean };

/** A switch between a few things of which one shows: the sides of the window, the parts of a dialog. */
export function Segmented<T extends string>(props: { value: T | null; options: Segment<T>[]; onChange: (value: T) => void; className?: string; small?: boolean }) {
  return (
    <span role="radiogroup" className={cn("inline-flex flex-none", props.className)}>
      {props.options.map((o) => (
        <Hint key={o.value} text={o.hint}>
          <button type="button" role="radio" aria-checked={props.value === o.value} disabled={o.disabled} className={cn(segment(props.value === o.value), props.small && "px-1.5 text-xs font-semibold")} onClick={() => props.onChange(o.value)}>
            {o.label}
          </button>
        </Hint>
      ))}
    </span>
  );
}
