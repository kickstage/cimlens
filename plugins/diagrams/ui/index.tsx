/**
 * What the Diagrams plugin brings to the window: a page that draws the diagram layout of the
 * model, and the way from an object to the diagrams that draw it. The drawing itself is
 * fetched when the page is first opened.
 */
import { lazy, useEffect, useState } from "react";
import type { Extension, Host, PageProps } from "@/Plugins";
import type { DiagramData, DiagramInfo } from "./Diagram";

const Diagram = lazy(() => import("./Diagram"));

/** What a tab of the page shows: one diagram, the first where none is named, with an object pointed out in it. */
type State = { diagram?: number; focus?: number | null; name?: string } | null | undefined;

/** The diagrams of the model on show, asked once per model. */
let listed: { model: number; all: Promise<DiagramInfo[]> } | undefined;
const diagramsOf = (host: Host) => {
  if (listed?.model !== host.model()) listed = { model: host.model(), all: host.call<DiagramInfo[]>("list").catch(() => []) };
  return listed.all;
};

function Page({ host, state, model }: PageProps) {
  const at = (state ?? {}) as NonNullable<State>;
  const [shown, setShown] = useState<{ all: DiagramInfo[]; data: DiagramData } | null>(null);
  useEffect(() => {
    let live = true;
    diagramsOf(host).then(async (all) => {
      const diagram = at.diagram ?? all[0]?.res;
      const data = diagram == null ? null : await host.call<DiagramData | null>("render", { diagram, focus: at.focus ?? null }).catch(() => null);
      if (live) setShown(data ? { all, data } : null);
    });
    return () => {
      live = false;
    };
  }, [host, model, at.diagram, at.focus]);
  if (!shown) return null;
  return (
    <Diagram
      key={shown.data.res}
      data={shown.data}
      all={shown.all}
      onPick={(diagram) => host.show("diagram", { diagram, name: shown.all.find((d) => d.res === diagram)?.name })}
      onSelect={host.select}
      onMenu={host.menu}
      onSave={(name, text) => host.save({ title: "Export the diagram as SVG", name, kind: "SVG", extension: "svg" }, text)}
    />
  );
}

const extension: Extension = {
  plugin: "diagrams",
  pages: [
    {
      id: "diagram",
      title: "Diagrams",
      hint: "The diagrams this model brings along (diagram layout profile)",
      offered: async (host) => (await diagramsOf(host)).length > 0,
      name: (state) => (state as State)?.name,
      place: {
        title: "Show in Diagram",
        button: "Show in diagram",
        hint: "Point this object out in a diagram",
        find: async (host, object, on) => {
          const all = await diagramsOf(host);
          if (all.length === 0) return [];
          // Asked on a diagram, the others are of interest: the object is in front of one already.
          const here = on ? ((on.state as State)?.diagram ?? all[0].res) : undefined;
          const found = await host.call<DiagramInfo[]>("of", { res: object.res });
          return found.filter((d) => d.res !== here).map((d) => ({ name: d.name, note: `${d.objects.toLocaleString()} ${d.objects === 1 ? "object" : "objects"}`, state: { diagram: d.res, focus: object.res, name: d.name } }));
        },
      },
      component: Page,
    },
  ],
};

export default extension;
