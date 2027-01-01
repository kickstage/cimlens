import { defineConfig } from "vitepress";

// One site from these pages, built twice: for the web (`pnpm build`), and with `--base /help/` into the
// application, where Help shows it (`pnpm build:help`).
export default defineConfig({
  title: "CIMlens",
  // Where the site is on the web; the copy inside the application has no address of its own.
  sitemap: { hostname: "https://docs.cimlens.com" },
  description: "A desktop application for looking into CGMES models, and how to build on it",
  // Pages keep their `.html`, so that they open the same from a server and from inside the application.
  cleanUrls: false,
  themeConfig: {
    nav: [
      { text: "Using CIMlens", link: "/guide/" },
      { text: "Writing plugins", link: "/plugins/" },
      { text: "Source", link: "https://github.com/kickstage/cimlens" },
    ],
    sidebar: [
      {
        text: "Using CIMlens",
        items: [
          { text: "Getting started", link: "/guide/" },
          { text: "Workspaces and files", link: "/guide/workspaces" },
          { text: "Finding your way", link: "/guide/browsing" },
          { text: "Editing and getting changes out", link: "/guide/editing" },
          { text: "Checking a model", link: "/guide/checking" },
          { text: "Comparing models", link: "/guide/comparing" },
          { text: "Asking the model", link: "/guide/query" },
          { text: "The Studio", link: "/guide/studio" },
          { text: "Plugins, AI clients and updates", link: "/guide/settings" },
          { text: "Keyboard shortcuts", link: "/guide/shortcuts" },
        ],
      },
      {
        text: "Writing plugins",
        items: [
          { text: "Overview", link: "/plugins/" },
          { text: "Your first plugin", link: "/plugins/first-plugin" },
          { text: "What a plugin can bring", link: "/plugins/backend" },
          { text: "A user interface of its own", link: "/plugins/interface" },
          { text: "Packaging, permissions and installing", link: "/plugins/packaging" },
        ],
      },
    ],
    // The index is part of the site, so search works without a connection.
    search: { provider: "local" },
    outline: [2, 3],
  },
});
