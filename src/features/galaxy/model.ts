import type { GalaxyDim, GalaxyNode } from '../../repository';

export const R_MIN = 14;
export const R_MAX = 60;
/** Share of the canvas the stars may cover before they are shrunk. */
const FILL = 0.3;
const MIN_SCALE = 0.4;

export interface Entry {
  dim: GalaxyDim;
  node: GalaxyNode;
}

export interface ModelNode extends GalaxyNode {
  /** Unique across dimensions: `dim:key`. */
  id: string;
  dim: GalaxyDim;
  /** Base radius before fitting to the canvas. */
  r: number;
}

/** Square-root scaling, so the area follows the frequency score. */
export function radius(score: number, max: number): number {
  if (!(max > 0) || !(score > 0)) return R_MIN;
  return R_MIN + (R_MAX - R_MIN) * Math.sqrt(Math.min(1, score / max));
}

/** Largest score first. */
export function buildModel(entries: Entry[]): ModelNode[] {
  const max = Math.max(0, ...entries.map((e) => e.node.score));
  return entries
    .map(({ dim, node }) => ({
      ...node,
      id: `${dim}:${node.key}`,
      dim,
      r: radius(node.score, max),
    }))
    .sort((a, b) => b.score - a.score || a.id.localeCompare(b.id));
}

/** Factor applied to every radius so crowded skies still fit. */
export function fitScale(nodes: { r: number }[], size: { width: number; height: number }): number {
  const area = nodes.reduce((sum, n) => sum + Math.PI * n.r * n.r, 0);
  const target = size.width * size.height * FILL;
  if (area <= 0 || target <= 0 || area <= target) return 1;
  return Math.max(MIN_SCALE, Math.sqrt(target / area));
}
