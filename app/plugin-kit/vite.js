/**
 * Builds the user interface of a plugin as the one module its package names (`"ui"` in plugin.json).
 *
 *   // vite.config.ts
 *   import react from "@vitejs/plugin-react";
 *   import cimlensPlugin from "@cimlens/plugin-kit/vite";
 *   export default { plugins: [react(), cimlensPlugin({ entry: "src/ui.tsx", outDir: "package/ui" })] };
 *
 * The module carries no React of its own: what it imports from `react` is taken from the window it is
 * loaded into, so that its components and the window's are of one piece.
 */
const SHARED = { react: "react", "react/jsx-runtime": "jsxRuntime", "react/jsx-dev-runtime": "jsxRuntime", "react-dom": "reactDom" };
const MARK = "\0cimlens-shared:";

export default function cimlensPlugin({ entry, outDir, file = "index.js" }) {
  return {
    name: "cimlens-plugin",
    enforce: "pre",
    config: () => ({
      build: { target: "es2022", outDir, emptyOutDir: true, lib: { entry, formats: ["es"], fileName: () => file }, rollupOptions: { output: { inlineDynamicImports: true }, treeshake: { propertyReadSideEffects: false } } },
    }),
    resolveId(source) {
      return source in SHARED ? MARK + source : null;
    },
    async load(id) {
      if (!id.startsWith(MARK)) return null;
      const source = id.slice(MARK.length);
      // The names are those of the React the plugin is built with; the values come from the window's.
      const names = Object.keys(await import(source)).filter((name) => name !== "default" && /^[A-Za-z_$][\w$]*$/.test(name));
      const lines = names.sort().map((name) => `export const ${name} = shared[${JSON.stringify(name)}];`);
      lines.push("export default shared;");
      return `const shared = globalThis.__cimlens[${JSON.stringify(SHARED[source])}];\n${lines.join("\n")}\n`;
    },
  };
}
