/**
 * What the Region Export plugin brings to the window: the dialog its export is asked for with, in place of a form.
 * It is fetched when the export is first chosen.
 */
import { lazy, Suspense } from "react";
import type { Extension, Host } from "@/Plugins";

const Region = lazy(() => import("./Region"));

const extension: Extension = {
  plugin: "regions",
  dialogs: {
    region: (props: { host: Host }) => (
      <Suspense fallback={null}>
        <Region host={props.host} />
      </Suspense>
    ),
  },
};
export default extension;
