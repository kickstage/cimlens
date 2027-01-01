import { useRef, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { Dialog as DialogPrimitive } from "radix-ui";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const SIZES = {
  default: "w-[min(820px,92vw)]",
  wide: "w-[min(1040px,94vw)]",
  form: "w-[min(560px,92vw)]",
};

/** Empty a field the way typing would, so that what listens to it hears of it. */
function clear(input: HTMLInputElement) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "");
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

/**
 * The frame every dialog stands in: what it is about on top, its content, and one row of
 * buttons at the bottom. What keeps the dialog open is on the left of that row; what ends it,
 * and the button the dialog is there for, on the right. Escape and a click beside it close it.
 */
export default function Dialog(props: {
  title: ReactNode;
  /** A switch between dialogs that go together, beside the title. */
  nav?: ReactNode;
  /** Said after the title, in passing. */
  subtitle?: ReactNode;
  /** How wide it is: `wide` for tables, `form` for a few fields. */
  size?: keyof typeof SIZES;
  className?: string;
  /** Hangs from a fixed place near the top instead of standing in the middle: for what grows as it is used. */
  top?: boolean;
  onClose: () => void;
  /** Switches for what the content shows; on the right of the title. */
  tools?: ReactNode;
  /** Buttons that do something and leave the dialog open. */
  actions?: ReactNode;
  /** A line about what the buttons do, or what they did. */
  note?: ReactNode;
  /** The button the dialog is there for, with those of its rank. */
  primary?: ReactNode;
  /** What the closing button is called: Cancel where the primary button ends the dialog too. */
  dismiss?: string;
  /** Keys the content handles itself, such as the arrows of a list. */
  onKeyDown?: (e: ReactKeyboardEvent<HTMLDivElement>) => void;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && props.onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-50 bg-black/25 data-[state=open]:animate-in data-[state=open]:fade-in-0" />
        <DialogPrimitive.Content
          ref={box}
          aria-describedby={undefined}
          className={cn(
            "fixed left-1/2 z-50 flex max-h-[76vh] -translate-x-1/2 flex-col rounded-lg border bg-background shadow-2xl outline-none data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-98",
            props.top ? "top-[12vh]" : "top-1/2 -translate-y-1/2",
            SIZES[props.size ?? "default"],
            props.className,
          )}
          onKeyDown={props.onKeyDown}
          // Keys reach the dialog wherever the focus was left; a field that asked for the focus keeps it.
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            if (!box.current?.contains(document.activeElement)) box.current?.focus();
          }}
          onEscapeKeyDown={(e) => {
            const t = e.target;
            // A search field with text in it is emptied by the first Escape; the second closes.
            if (t instanceof HTMLInputElement && t.type === "search" && t.value) {
              e.preventDefault();
              clear(t);
            } else if (t instanceof Element && t.closest("[data-escape]")) {
              // What is being typed there is given up; the dialog stays.
              e.preventDefault();
            }
          }}
        >
          <header className="flex flex-none items-center gap-1.5 border-b px-3.5 py-2.5">
            <DialogPrimitive.Title className="text-base font-semibold">{props.title}</DialogPrimitive.Title>
            {props.nav}
            {props.subtitle ? <span className="text-muted-foreground">{props.subtitle}</span> : null}
            <span className="flex-1" />
            {props.tools}
          </header>
          {props.children}
          <footer className="flex flex-none items-center gap-1.5 border-t px-3.5 py-2 [&_button]:flex-none">
            {props.actions}
            <span className="min-w-0 flex-1 pr-2 text-xs text-muted-foreground [overflow-wrap:anywhere]">{props.note}</span>
            <Button variant="outline" onClick={props.onClose}>
              {props.dismiss ?? "Close"}
            </Button>
            {props.primary}
          </footer>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

/** What a dialog is about: it scrolls where it does not fit. Text it starts with keeps the distance from the header that a headed group has. */
export function DialogBody({ className, ...props }: React.ComponentProps<"div">) {
  return <div className={cn("min-h-0 overflow-auto px-3.5 pb-3 [&>p:first-child]:mt-3", className)} {...props} />;
}

/** A dialog's fields, each with what it is called on its left. */
export function DialogForm({ className, ...props }: React.ComponentProps<"div">) {
  return <div className={cn("grid min-h-0 grid-cols-[110px_1fr] items-center gap-x-2.5 gap-y-2 overflow-auto px-3.5 pt-3 pb-3 [&>label]:text-muted-foreground", className)} {...props} />;
}

/** What went wrong, over the content of a dialog. */
export function DialogError({ className, ...props }: React.ComponentProps<"p">) {
  return <p className={cn("mx-3.5 mt-2 mb-0 text-destructive select-text [overflow-wrap:anywhere] whitespace-pre-wrap", className)} {...props} />;
}
