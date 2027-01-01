/**
 * CIMlens as something to build on: a build with plugins that bring a user interface of
 * their own has an entry of its own, which starts the window with their extensions.
 */
import "./index.css";
import { lib } from "./shared";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { setExtensions, type Extension } from "./Plugins";
import { invoke } from "@tauri-apps/api/core";

/** When this script ran; with the moment the page was asked for and the first picture, it says where a start's time went. */
const ran = Date.now();

export type { Extension, Host, ObjectInfo } from "./Plugins";
export type { Param } from "./Ask";
export const { Dialog, DialogBody, DialogForm, DialogError, Button, Input, Textarea, Label, Checkbox, NativeSelect, NativeSelectOption, Hint } = lib;

/** Draw the window into the element `root`, with what the build's plugins bring along. */
export function start(options: { extensions?: Extension[]; root?: HTMLElement } = {}) {
  setExtensions(options.extensions ?? []);
  createRoot(options.root ?? document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
  // After the second frame the first picture is on the screen. Written out only where the application was asked to time its start.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      void invoke("startup_marks", { marks: [["page asked for", performance.timeOrigin], ["script run", ran], ["first picture", Date.now()]] }).catch(() => {});
    }),
  );
}
