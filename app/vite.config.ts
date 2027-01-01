import path from "node:path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, type Plugin } from "vite";

/**
 * The plugins that are part of CIMlens keep their side of the window in their own folders (`plugins/<id>/ui`), outside
 * this one. What they import by name is what this application has installed, so it is looked up from here.
 */
const pluginsDir = path.resolve(import.meta.dirname, "../plugins");
const fromPlugins = (): Plugin => ({
  name: "cimlens-plugins",
  enforce: "pre",
  async resolveId(source, importer, options) {
    if (!importer || !path.resolve(importer).startsWith(pluginsDir + path.sep) || /^[./]|^@\/|^\0/.test(source)) return null;
    return this.resolve(source, path.resolve(import.meta.dirname, "src/main.tsx"), { ...options, skipSelf: true });
  },
});

export default defineConfig({
  plugins: [fromPlugins(), react(), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  clearScreen: false,
  server: { port: 1420, strictPort: true, fs: { allow: [".."] } },
  build: { target: "es2022" },
});
