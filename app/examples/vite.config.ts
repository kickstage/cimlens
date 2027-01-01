// Builds the example plugin's user interface as the module of its package; run from `app` by `examples/plugin-demo/pack.sh`.
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import cimlensPlugin from "../plugin-kit/vite.js";

export default defineConfig({
  plugins: [react(), cimlensPlugin({ entry: "examples/demo.tsx", outDir: "../target/plugin-demo/ui" })],
});
