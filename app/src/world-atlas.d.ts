/** Natural Earth outlines as TopoJSON; only what the map reads. */
declare module "world-atlas/*.json" {
  const topology: {
    transform: { scale: [number, number]; translate: [number, number] };
    /** Per arc its points, each a step from the one before. */
    arcs: [number, number][][];
    objects: { land: { geometries: { type: string; arcs: number[][][] }[] } };
  };
  export default topology;
}
