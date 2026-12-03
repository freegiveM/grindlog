import {
  forceCollide,
  forceSimulation,
  forceX,
  forceY,
  type Simulation,
  type SimulationNodeDatum,
} from 'd3-force';
import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';

import { fitScale, type ModelNode } from './model';
import {
  physicsOf,
  type Background,
  type Effect,
  type GalaxyTheme,
  type Point,
  type Size,
} from './theme';

export interface GalaxyCanvasProps {
  /** Largest first; Tab follows this order. */
  nodes: ModelNode[];
  theme: GalaxyTheme;
  reducedMotion: boolean;
  meteors: boolean;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  onOpen: (id: string) => void;
}

interface SimNode extends SimulationNodeDatum {
  id: string;
  model: ModelNode;
  /** 1 right after a hit, decays to 0. */
  pulse: number;
}

interface Drag {
  node: SimNode;
  start: Point;
  last: Point;
  lastT: number;
  /** Pointer velocity in px/ms. */
  v: Point;
  moved: boolean;
}

interface World {
  sim: Simulation<SimNode, undefined>;
  nodes: SimNode[];
  effects: Effect[];
  bg: Background | null;
  size: Size;
  scale: number;
  hover: SimNode | null;
  /** Keyboard focus, index into `nodes`; -1 for none. */
  focus: number;
  drag: Drag | null;
  /** Pointer pressed on empty sky. */
  press: Point | null;
  parallax: Point;
  target: Point;
}

const LABEL_MIN_R = 24;
const CLICK_SLOP = 4;
const PARALLAX = 18;
const FRAME_MS = 16;
const THROW = 0.8;
const HIT_PUSH = 2.4;
/** A drag released after resting this long is not thrown. */
const THROW_STALE_MS = 80;

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));

const describe = (m: ModelNode) => `${m.label}，${m.group}，练习 ${m.count} 次`;

function configure(world: World, theme: GalaxyTheme) {
  const { width, height } = world.size;
  const tune = physicsOf(theme);
  world.scale = fitScale(
    world.nodes.map((n) => n.model),
    world.size,
  );
  // Each colour group gets its own spot on an ellipse, so groups cluster.
  const groups = [...new Set(world.nodes.map((n) => n.model.group))].sort();
  const ring = groups.length > 1 ? Math.min(width, height) * 0.27 : 0;
  const centers = new Map<string, Point>(
    groups.map((g, i) => {
      const a = (i / groups.length) * Math.PI * 2 - Math.PI / 2;
      return [g, { x: width / 2 + Math.cos(a) * ring * 1.3, y: height / 2 + Math.sin(a) * ring }];
    }),
  );
  const at = (n: SimNode) => centers.get(n.model.group) ?? { x: width / 2, y: height / 2 };
  const scale = world.scale;
  world.sim
    .force(
      'collide',
      forceCollide<SimNode>((n) => n.model.r * scale + tune.collidePadding)
        .strength(0.9)
        .iterations(2),
    )
    .force('gx', forceX<SimNode>((n) => at(n).x).strength(tune.groupStrength))
    .force('gy', forceY<SimNode>((n) => at(n).y).strength(tune.groupStrength))
    .force('cx', forceX<SimNode>(width / 2).strength(tune.centerStrength))
    .force('cy', forceY<SimNode>(height / 2).strength(tune.centerStrength));
}

function pick(world: World, p: Point): SimNode | null {
  for (const n of [...world.nodes].reverse()) {
    const r = n.model.r * world.scale + 2;
    if (((n.x ?? 0) - p.x) ** 2 + ((n.y ?? 0) - p.y) ** 2 <= r * r) return n;
  }
  return null;
}

function render(
  ctx: CanvasRenderingContext2D,
  world: World,
  props: GalaxyCanvasProps,
  time: number,
  dt: number,
) {
  const { width, height } = world.size;
  const { sim, scale } = world;
  if (world.drag || sim.alpha() > sim.alphaMin()) sim.tick();
  for (const n of world.nodes) {
    const r = n.model.r * scale;
    n.x = clamp(n.x ?? width / 2, r, width - r);
    n.y = clamp(n.y ?? height / 2, r, height - r);
    n.pulse = Math.max(0, n.pulse - dt / 420);
  }
  const ease = props.reducedMotion ? 1 : Math.min(1, dt / 240);
  world.parallax = {
    x: world.parallax.x + (world.target.x - world.parallax.x) * ease,
    y: world.parallax.y + (world.target.y - world.parallax.y) * ease,
  };

  ctx.clearRect(0, 0, width, height);
  world.bg?.draw(ctx, {
    offset: world.parallax,
    time,
    dt,
    twinkle: !props.reducedMotion,
    meteors: props.meteors && !props.reducedMotion,
  });

  const focusId = world.focus >= 0 ? (world.nodes[world.focus]?.id ?? null) : null;
  const drag = world.drag;
  const items = world.nodes.map((n) => {
    const s = {
      hovered: world.hover === n,
      selected: props.selectedId === n.id,
      focused: focusId === n.id,
      dragging: drag !== null && drag.node === n && drag.moved,
    };
    return { n, s, emph: s.hovered || s.selected || s.focused || s.dragging };
  });
  // Emphasised stars last, so their labels stay on top.
  items.sort((a, b) => Number(a.emph) - Number(b.emph));
  for (const { n, s } of items) {
    const r = n.model.r * scale * (1 + 0.16 * Math.sin(n.pulse * Math.PI));
    props.theme.drawNode(
      ctx,
      {
        id: n.id,
        label: n.model.label,
        group: n.model.group,
        x: n.x ?? 0,
        y: n.y ?? 0,
        r,
        color: props.theme.palette(n.model.group),
      },
      { ...s, pulse: n.pulse, showLabel: r >= LABEL_MIN_R },
    );
  }
  world.effects = world.effects.filter((e) => e.step(ctx, dt));
}

const local = (e: MouseEvent<HTMLCanvasElement>): Point => {
  const rect = e.currentTarget.getBoundingClientRect();
  return { x: e.clientX - rect.left, y: e.clientY - rect.top };
};

/** d3-force simulation drawn on a Canvas 2D by the current theme. */
export function GalaxyCanvas(props: GalaxyCanvasProps) {
  const { nodes, theme } = props;
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const worldRef = useRef<World | null>(null);
  // Latest props for the animation loop and event handlers.
  const live = useRef(props);
  const [announce, setAnnounce] = useState('');

  useEffect(() => {
    live.current = props;
  });

  useEffect(() => {
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !wrap || !ctx) return;
    const world: World = {
      sim: forceSimulation<SimNode>([]).alphaDecay(0.025).velocityDecay(0.32).stop(),
      nodes: [],
      effects: [],
      bg: null,
      size: { width: 0, height: 0 },
      scale: 1,
      hover: null,
      focus: -1,
      drag: null,
      press: null,
      parallax: { x: 0, y: 0 },
      target: { x: 0, y: 0 },
    };
    worldRef.current = world;

    const resize = () => {
      const { width, height } = wrap.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.max(1, Math.round(width * dpr));
      canvas.height = Math.max(1, Math.round(height * dpr));
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      world.size = { width, height };
      world.bg = live.current.theme.createBackground(ctx, world.size);
      configure(world, live.current.theme);
      world.sim.alpha(Math.max(world.sim.alpha(), 0.3));
    };
    const observer = new ResizeObserver(resize);
    observer.observe(wrap);
    resize();

    let raf = 0;
    let last = performance.now();
    const frame = (t: number) => {
      raf = requestAnimationFrame(frame);
      const dt = Math.min(64, t - last);
      last = t;
      render(ctx, world, live.current, t, dt);
    };
    const start = () => {
      if (raf || document.hidden) return;
      last = performance.now();
      raf = requestAnimationFrame(frame);
    };
    const stop = () => {
      cancelAnimationFrame(raf);
      raf = 0;
    };
    // Hidden or minimised window: no frames at all.
    const onVisibility = () => (document.hidden ? stop() : start());
    document.addEventListener('visibilitychange', onVisibility);
    start();
    return () => {
      stop();
      observer.disconnect();
      document.removeEventListener('visibilitychange', onVisibility);
      world.sim.stop();
      worldRef.current = null;
    };
  }, []);

  useEffect(() => {
    const world = worldRef.current;
    const ctx = canvasRef.current?.getContext('2d');
    if (!world || !ctx || !world.size.width) return;
    world.bg = theme.createBackground(ctx, world.size);
  }, [theme]);

  useEffect(() => {
    const world = worldRef.current;
    if (!world) return;
    const prev = new Map(world.nodes.map((n) => [n.id, n]));
    const { width, height } = world.size;
    // Keep positions of stars that stay; new ones appear near the centre.
    world.nodes = nodes.map((model) => {
      const old = prev.get(model.id);
      if (old) {
        old.model = model;
        return old;
      }
      return {
        id: model.id,
        model,
        pulse: 0,
        x: width / 2 + (Math.random() - 0.5) * width * 0.5,
        y: height / 2 + (Math.random() - 0.5) * height * 0.5,
      };
    });
    world.sim.nodes(world.nodes);
    configure(world, theme);
    world.sim.alpha(0.9);
    if (world.focus >= world.nodes.length) world.focus = -1;
    if (world.hover && !world.nodes.includes(world.hover)) world.hover = null;
  }, [nodes, theme]);

  const focusOn = (world: World, index: number) => {
    world.focus = index;
    const n = world.nodes[index];
    if (!n) return;
    live.current.onSelect(n.id);
    setAnnounce(describe(n.model));
  };

  const hit = (world: World, node: SimNode, from: Point) => {
    const p = live.current;
    const dx = (node.x ?? 0) - from.x;
    const dy = (node.y ?? 0) - from.y;
    const len = Math.hypot(dx, dy) || 1;
    node.vx = (node.vx ?? 0) + (dx / len) * HIT_PUSH;
    node.vy = (node.vy ?? 0) + (dy / len) * HIT_PUSH;
    world.sim.alpha(Math.max(world.sim.alpha(), 0.2));
    if (!p.reducedMotion) {
      node.pulse = 1;
      const effect = p.theme.burst?.(from, p.theme.palette(node.model.group));
      if (effect) world.effects.push(effect);
    }
    focusOn(world, world.nodes.indexOf(node));
  };

  const onPointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const world = worldRef.current;
    if (!world || e.button !== 0) return;
    const p = local(e);
    const node = pick(world, p);
    if (!node) {
      world.press = p;
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    node.fx = node.x;
    node.fy = node.y;
    world.drag = { node, start: p, last: p, lastT: e.timeStamp, v: { x: 0, y: 0 }, moved: false };
    world.sim.alphaTarget(0.25).alpha(Math.max(world.sim.alpha(), 0.25));
  };

  const onPointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const world = worldRef.current;
    if (!world) return;
    const p = local(e);
    const { width, height } = world.size;
    if (width && height) {
      world.target = { x: (0.5 - p.x / width) * PARALLAX, y: (0.5 - p.y / height) * PARALLAX };
    }
    const d = world.drag;
    if (d) {
      if (!d.moved && Math.hypot(p.x - d.start.x, p.y - d.start.y) > CLICK_SLOP) d.moved = true;
      if (d.moved) {
        const elapsed = Math.max(1, e.timeStamp - d.lastT);
        d.v = { x: (p.x - d.last.x) / elapsed, y: (p.y - d.last.y) / elapsed };
        d.node.fx = p.x;
        d.node.fy = p.y;
      }
      d.last = p;
      d.lastT = e.timeStamp;
    } else {
      world.hover = pick(world, p);
    }
    e.currentTarget.style.cursor = d?.moved ? 'grabbing' : d || world.hover ? 'grab' : 'default';
  };

  const onPointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const world = worldRef.current;
    if (!world) return;
    const d = world.drag;
    world.drag = null;
    world.sim.alphaTarget(0);
    if (d) {
      d.node.fx = null;
      d.node.fy = null;
      if (d.moved) {
        // Throw: keep the pointer's velocity, unless it rested before release.
        const fresh = e.timeStamp - d.lastT < THROW_STALE_MS;
        d.node.vx = fresh ? d.v.x * FRAME_MS * THROW : 0;
        d.node.vy = fresh ? d.v.y * FRAME_MS * THROW : 0;
        world.sim.alpha(Math.max(world.sim.alpha(), 0.3));
      } else {
        hit(world, d.node, d.start);
      }
    } else if (world.press) {
      world.focus = -1;
      live.current.onSelect(null);
    }
    world.press = null;
  };

  const onPointerLeave = () => {
    const world = worldRef.current;
    if (!world) return;
    world.hover = null;
    world.target = { x: 0, y: 0 };
  };

  const onDoubleClick = (e: MouseEvent<HTMLCanvasElement>) => {
    const world = worldRef.current;
    const node = world && pick(world, local(e));
    if (node) live.current.onOpen(node.id);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLCanvasElement>) => {
    const world = worldRef.current;
    if (!world || !world.nodes.length) return;
    if (e.key === 'Tab') {
      const step = e.shiftKey ? -1 : 1;
      const next = world.focus < 0 ? (e.shiftKey ? world.nodes.length - 1 : 0) : world.focus + step;
      if (next < 0 || next >= world.nodes.length) {
        // Past the last star: let focus leave the canvas.
        world.focus = -1;
        return;
      }
      e.preventDefault();
      focusOn(world, next);
    } else if (e.key === 'Enter' && world.focus >= 0) {
      e.preventDefault();
      const n = world.nodes[world.focus];
      if (n) live.current.onOpen(n.id);
    } else if (e.key === 'Escape') {
      world.focus = -1;
      live.current.onSelect(null);
    }
  };

  return (
    <div ref={wrapRef} className="galaxy-canvas">
      <canvas
        ref={canvasRef}
        tabIndex={0}
        role="application"
        aria-roledescription="星图"
        aria-label={`星图，共 ${nodes.length} 颗星球。按 Tab 切换星球，Enter 查看详情。`}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onPointerLeave={onPointerLeave}
        onDoubleClick={onDoubleClick}
        onKeyDown={onKeyDown}
      />
      <p className="galaxy-sr" aria-live="polite">
        {announce}
      </p>
    </div>
  );
}
