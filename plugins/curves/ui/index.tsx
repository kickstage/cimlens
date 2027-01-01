/**
 * What the Curves and Tables plugin brings to the window: a section on the page of an object that owns points,
 * such as a tap changer table or a capability curve. What draws it is fetched when the first such object is shown.
 */
import { lazy, Suspense, useEffect, useState } from "react";
import type { Extension, Host, ObjectInfo } from "@/Plugins";
import type { PointsData } from "./Points";

const Points = lazy(() => import("./Points"));

type Found = { points: PointsData | null; linked: boolean };

function Section(props: { host: Host; object: ObjectInfo; edits: number }) {
  const { host, object, edits } = props;
  const [found, setFound] = useState<Found | null>(null);
  useEffect(() => {
    let live = true;
    host
      .call<Found>("of", { id: object.id })
      .then((f) => live && setFound(f))
      .catch(() => live && setFound(null));
    return () => {
      live = false;
    };
  }, [host, object.id, edits]);
  if (!found?.points) return null;
  return (
    <Suspense fallback={null}>
      <Points points={found.points} linked={found.linked} onSelect={host.select} onDefine={host.define} />
    </Suspense>
  );
}

const extension: Extension = { plugin: "curves", panels: [{ component: Section }] };
export default extension;
