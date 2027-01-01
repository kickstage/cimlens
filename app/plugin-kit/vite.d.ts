import type { Plugin } from "vite";

/** Builds the user interface of a plugin as one module without a React of its own. */
export default function cimlensPlugin(options: { entry: string; outDir: string; file?: string }): Plugin;
