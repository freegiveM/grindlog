/**
 * Galaxy rendering themes. The page and the canvas only depend on this
 * interface; concrete themes register themselves (see `builtin.ts`).
 */

export interface Size {
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

/** What a theme gets to draw for one star in one frame. */
export interface NodeSnapshot {
  id: string;
  label: string;
  group: string;
  x: number;
  y: number;
  /** Current radius, including the hit bounce. */
  r: number;
  color: string;
}

export interface NodeState {
  hovered: boolean;
  selected: boolean;
  /** Keyboard focus. */
  focused: boolean;
  dragging: boolean;
  /** 1 right after a hit, decays to 0. */
  pulse: number;
  /** The label fits inside the star. */
  showLabel: boolean;
}

export interface BackgroundView {
  /** Parallax offset in px. */
  offset: Point;
  time: number;
  dt: number;
  twinkle: boolean;
  meteors: boolean;
}

export interface Background {
  draw(ctx: CanvasRenderingContext2D, view: BackgroundView): void;
}

export interface Effect {
  /** Draws one frame; returns false once finished. */
  step(ctx: CanvasRenderingContext2D, dt: number): boolean;
}

export interface PhysicsTuning {
  centerStrength: number;
  groupStrength: number;
  collidePadding: number;
}

export interface GalaxyTheme {
  /** 'night', 'minimal'…; persisted in settings later. */
  id: string;
  name: string;
  /** Design-token variant class, e.g. 'theme-night'. */
  tokens: string;
  /** Group to main colour; unknown groups must still get a colour. */
  palette(group: string): string;
  /** Built once and again whenever the canvas is resized. */
  createBackground(ctx: CanvasRenderingContext2D, size: Size): Background;
  drawNode(ctx: CanvasRenderingContext2D, node: NodeSnapshot, state: NodeState): void;
  /** Hit effect; `null` means none. Not called with reduced motion. */
  burst?(at: Point, color: string): Effect | null;
  /** Physics tweaks, clamped to a whitelist. */
  physics?: Partial<PhysicsTuning>;
}

export const DEFAULT_PHYSICS: PhysicsTuning = {
  centerStrength: 0.02,
  groupStrength: 0.06,
  collidePadding: 4,
};

const LIMITS: Record<keyof PhysicsTuning, [number, number]> = {
  centerStrength: [0, 0.1],
  groupStrength: [0, 0.2],
  collidePadding: [0, 16],
};

export function physicsOf(theme: GalaxyTheme): PhysicsTuning {
  const out = { ...DEFAULT_PHYSICS };
  for (const k of Object.keys(LIMITS) as (keyof PhysicsTuning)[]) {
    const v = theme.physics?.[k];
    if (typeof v === 'number' && Number.isFinite(v)) {
      const [lo, hi] = LIMITS[k];
      out[k] = Math.min(hi, Math.max(lo, v));
    }
  }
  return out;
}

export const DEFAULT_THEME = 'night';

export const galaxyThemes = new Map<string, GalaxyTheme>();

export function registerTheme(theme: GalaxyTheme) {
  galaxyThemes.set(theme.id, theme);
}

/** Falls back to the night theme for unknown ids. */
export function getTheme(id: string): GalaxyTheme {
  const theme = galaxyThemes.get(id) ?? galaxyThemes.get(DEFAULT_THEME);
  if (!theme) throw new Error('no galaxy theme registered');
  return theme;
}
