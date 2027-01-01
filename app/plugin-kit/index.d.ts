/**
 * What the user interface of a plugin is written against. Its module's default export is an `Extension`;
 * its components are React components that are given a `Host` to reach the plugin's backend and the window by.
 * The controls are the window's own (shadcn/ui): a plugin's module has no stylesheet, so it is drawn with these.
 */
export type { Extension, Host, ObjectInfo } from "../src/Plugins";
export type { Param } from "../src/Ask";
type Lib = (typeof import("../src/shared"))["lib"];
export declare const Dialog: Lib["Dialog"];
export declare const DialogBody: Lib["DialogBody"];
export declare const DialogForm: Lib["DialogForm"];
export declare const DialogError: Lib["DialogError"];
export declare const Button: Lib["Button"];
export declare const Input: Lib["Input"];
export declare const Textarea: Lib["Textarea"];
export declare const Label: Lib["Label"];
export declare const Checkbox: Lib["Checkbox"];
export declare const NativeSelect: Lib["NativeSelect"];
export declare const NativeSelectOption: Lib["NativeSelectOption"];
export declare const Hint: Lib["Hint"];
