/**
 * What the Map plugin brings to the window: a page with the stations and lines the model
 * gives a place, and the way from an object to where it is. The map itself is fetched when
 * the page is first opened.
 */
import { lazy, useEffect, useState } from "react";
import type { Extension, Host, PageProps } from "@/Plugins";
import type { Geo } from "./Map";

const GeoMap = lazy(() => import("./Map"));

/** What a tab of the page shows: the map, with one station or line pointed out. */
type State = { focus?: number | null } | null | undefined;

/** What the model on show locates, asked once per model, and the objects among it. */
let fetched: { model: number; geo: Promise<Geo | null>; located: Promise<Set<number>> } | undefined;
const geoOf = (host: Host) => {
  if (fetched?.model !== host.model()) {
    const geo = host.call<Geo | null>("geo").catch(() => null);
    fetched = { model: host.model(), geo, located: geo.then((g) => new Set([...(g?.sites ?? []), ...(g?.lines ?? [])].map((o) => o.res))) };
  }
  return fetched;
};

function Page({ host, state, model }: PageProps) {
  const [geo, setGeo] = useState<Geo | null>(null);
  useEffect(() => {
    let live = true;
    geoOf(host).geo.then((g) => live && setGeo(g));
    return () => {
      live = false;
    };
  }, [host, model]);
  return geo ? <GeoMap geo={geo} focus={(state as State)?.focus ?? null} onSelect={host.select} onMenu={host.menu} /> : null;
}

const extension: Extension = {
  plugin: "map",
  pages: [
    {
      id: "map",
      title: "Map",
      hint: "Substations and lines on a map, from the locations in the model",
      offered: async (host) => !!(await geoOf(host).geo),
      place: {
        title: "Show on Map",
        button: "Show on map",
        hint: "Show where this object is on the map",
        find: async (host, object, on) => {
          if (on) return [];
          const located = await geoOf(host).located;
          // An object inside a located station is shown at that station.
          const place = [object.res, ...[...object.path].reverse()].find((res) => located.has(res));
          return place === undefined ? [] : [{ name: "Map", state: { focus: place } }];
        },
      },
      component: Page,
    },
  ],
};

export default extension;
