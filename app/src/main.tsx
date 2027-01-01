import { start } from "./lib";
import type { Extension } from "./Plugins";

// The example plugin's user interface, for a build that has the plugin (`--features demo`).
const extensions: Extension[] = import.meta.env.VITE_CIMLENS_DEMO ? [(await import("../examples/demo")).default] : [];
start({ extensions });
