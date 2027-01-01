import type { ReactNode } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

/**
 * What a control does, said when the pointer rests on it. For buttons and switches; the rows of long
 * lists and the cells of tables keep the `title` attribute, which costs nothing per row.
 */
export function Hint(props: { text?: ReactNode; side?: "top" | "bottom" | "left" | "right"; children: ReactNode }) {
  if (!props.text) return <>{props.children}</>;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{props.children}</TooltipTrigger>
      <TooltipContent side={props.side} className="max-w-96 text-left whitespace-pre-line">
        {props.text}
      </TooltipContent>
    </Tooltip>
  );
}
