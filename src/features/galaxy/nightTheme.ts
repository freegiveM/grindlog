import {
  registerTheme,
  type Background,
  type Effect,
  type GalaxyTheme,
  type NodeSnapshot,
  type NodeState,
  type Point,
  type Size,
} from './theme';

const TAU = Math.PI * 2;
const FONT = '"Segoe UI", "Microsoft YaHei UI", "PingFang SC", sans-serif';

/** Fixed hues for common categories; anything else is hashed. */
const KNOWN_HUES: Record<string, number> = {
  Java: 24,
  JVM: 38,
  并发: 280,
  Spring: 140,
  MySQL: 205,
  Redis: 2,
  网络: 172,
  OS: 232,
  分布式: 318,
  设计模式: 52,
  消息队列: 96,
};

const hueByColor = new Map<string, number>();

function hueOf(group: string): number {
  const known = KNOWN_HUES[group];
  if (known !== undefined) return known;
  let h = 0;
  for (const c of group) h = (h * 31 + (c.codePointAt(0) ?? 0)) % 360;
  return h;
}

const hsl = (h: number, s: number, l: number, a = 1) => `hsl(${h} ${s}% ${l}% / ${a})`;
const rand = (lo: number, hi: number) => lo + Math.random() * (hi - lo);

function palette(group: string): string {
  const h = hueOf(group);
  const color = hsl(h, 70, 64);
  hueByColor.set(color, h);
  return color;
}

const hueFrom = (color: string) => hueByColor.get(color) ?? 210;

// ---------- Background ----------

const MARGIN = 40;
const LAYERS = [
  { density: 1 / 5200, size: [0.3, 0.9], alpha: [0.25, 0.6], depth: 0.25 },
  { density: 1 / 14000, size: [0.6, 1.3], alpha: [0.4, 0.85], depth: 0.6 },
  { density: 1 / 38000, size: [1, 1.8], alpha: [0.6, 1], depth: 1 },
] as const;

interface Meteor {
  x: number;
  y: number;
  vx: number;
  vy: number;
  age: number;
  life: number;
}

function createBackground(ctx: CanvasRenderingContext2D, size: Size): Background {
  const { width, height } = size;
  const dpr = ctx.getTransform().a || 1;
  const w = width + MARGIN * 2;
  const h = height + MARGIN * 2;
  // Stars are pre-rendered once per layer; frames only translate them.
  const layers = LAYERS.map((l) => {
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(w * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    const g = canvas.getContext('2d');
    if (g) {
      g.scale(dpr, dpr);
      const n = Math.round(w * h * l.density);
      for (let i = 0; i < n; i++) {
        const tint = Math.random();
        const rgb = tint < 0.15 ? '255 228 196' : tint < 0.35 ? '200 214 255' : '240 242 255';
        g.fillStyle = `rgb(${rgb} / ${rand(l.alpha[0], l.alpha[1])})`;
        g.beginPath();
        g.arc(Math.random() * w, Math.random() * h, rand(l.size[0], l.size[1]), 0, TAU);
        g.fill();
      }
    }
    return { canvas, depth: l.depth };
  });
  const twinkles = Array.from(
    { length: Math.min(40, Math.round((width * height) / 30000)) },
    () => ({
      x: Math.random() * width,
      y: Math.random() * height,
      r: rand(0.8, 1.8),
      phase: Math.random() * TAU,
      speed: rand(0.0008, 0.0024),
    }),
  );
  const sky = ctx.createLinearGradient(0, 0, 0, height);
  sky.addColorStop(0, '#0e1122');
  sky.addColorStop(1, '#07080f');
  const cx = width * 0.72;
  const cy = height * 0.28;
  const nebula = ctx.createRadialGradient(cx, cy, 0, cx, cy, Math.max(width, height) * 0.65);
  nebula.addColorStop(0, 'hsl(252 60% 34% / 0.2)');
  nebula.addColorStop(1, 'hsl(252 60% 34% / 0)');
  let meteor: Meteor | null = null;

  return {
    draw(c, view) {
      c.fillStyle = sky;
      c.fillRect(0, 0, width, height);
      c.fillStyle = nebula;
      c.fillRect(0, 0, width, height);
      for (const l of layers) {
        c.drawImage(
          l.canvas,
          -MARGIN + view.offset.x * l.depth,
          -MARGIN + view.offset.y * l.depth,
          w,
          h,
        );
      }
      if (view.twinkle) {
        for (const t of twinkles) {
          const a = 0.5 + 0.5 * Math.sin(view.time * t.speed + t.phase);
          c.fillStyle = `rgb(235 240 255 / ${a * 0.9})`;
          c.beginPath();
          c.arc(
            t.x + view.offset.x * 0.6,
            t.y + view.offset.y * 0.6,
            t.r * (0.6 + a * 0.5),
            0,
            TAU,
          );
          c.fill();
        }
      }
      if (!view.meteors) {
        meteor = null;
        return;
      }
      if (!meteor && Math.random() < view.dt / 9000) {
        const speed = rand(0.7, 1.1);
        meteor = {
          x: rand(width * 0.3, width),
          y: rand(0, height * 0.35),
          vx: -speed * 0.85,
          vy: speed * 0.45,
          age: 0,
          life: rand(700, 1000),
        };
      }
      if (meteor) {
        const m = meteor;
        m.age += view.dt;
        m.x += m.vx * view.dt;
        m.y += m.vy * view.dt;
        const fade = 1 - m.age / m.life;
        const tx = m.x - m.vx * 160;
        const ty = m.y - m.vy * 160;
        const trail = c.createLinearGradient(m.x, m.y, tx, ty);
        trail.addColorStop(0, `rgb(255 255 255 / ${0.9 * fade})`);
        trail.addColorStop(1, 'rgb(255 255 255 / 0)');
        c.strokeStyle = trail;
        c.lineWidth = 1.6;
        c.beginPath();
        c.moveTo(m.x, m.y);
        c.lineTo(tx, ty);
        c.stroke();
        if (m.age >= m.life) meteor = null;
      }
    },
  };
}

// ---------- Stars ----------

function fit(ctx: CanvasRenderingContext2D, text: string, max: number): string {
  if (ctx.measureText(text).width <= max) return text;
  let s = text;
  while (s.length > 1 && ctx.measureText(`${s}…`).width > max) s = s.slice(0, -1);
  return `${s}…`;
}

function drawNode(ctx: CanvasRenderingContext2D, n: NodeSnapshot, s: NodeState) {
  const hue = hueFrom(n.color);
  const emph = s.hovered || s.selected || s.focused || s.dragging;

  const haloR = n.r * (emph ? 2 : 1.6);
  const halo = ctx.createRadialGradient(n.x, n.y, n.r * 0.8, n.x, n.y, haloR);
  halo.addColorStop(0, hsl(hue, 80, 65, emph ? 0.38 : 0.2));
  halo.addColorStop(1, hsl(hue, 80, 65, 0));
  ctx.fillStyle = halo;
  ctx.beginPath();
  ctx.arc(n.x, n.y, haloR, 0, TAU);
  ctx.fill();

  const body = ctx.createRadialGradient(
    n.x - n.r * 0.35,
    n.y - n.r * 0.4,
    n.r * 0.1,
    n.x,
    n.y,
    n.r,
  );
  body.addColorStop(0, hsl(hue, 85, 82));
  body.addColorStop(0.55, hsl(hue, 62, 56));
  body.addColorStop(1, hsl(hue, 55, 30));
  ctx.fillStyle = body;
  ctx.beginPath();
  ctx.arc(n.x, n.y, n.r, 0, TAU);
  ctx.fill();

  if (s.selected || s.focused) {
    ctx.strokeStyle = s.focused ? 'rgb(255 255 255 / 0.95)' : 'rgb(255 255 255 / 0.7)';
    ctx.lineWidth = 1.5;
    ctx.setLineDash(s.focused ? [4, 3] : []);
    ctx.beginPath();
    ctx.arc(n.x, n.y, n.r + 5, 0, TAU);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  if (s.showLabel) {
    const size = Math.max(11, Math.min(15, n.r / 3));
    ctx.font = `600 ${size}px ${FONT}`;
    ctx.shadowColor = 'rgb(0 0 0 / 0.6)';
    ctx.shadowBlur = 4;
    ctx.fillStyle = '#fff';
    ctx.fillText(fit(ctx, n.label, n.r * 1.7), n.x, n.y);
    ctx.shadowBlur = 0;
  } else if (emph) {
    ctx.font = `500 12px ${FONT}`;
    const text = fit(ctx, n.label, 220);
    const tw = ctx.measureText(text).width + 14;
    const ty = n.y + n.r + 16;
    ctx.fillStyle = 'rgb(16 19 30 / 0.9)';
    ctx.strokeStyle = hsl(hue, 70, 64, 0.6);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.roundRect(n.x - tw / 2, ty - 10, tw, 20, 6);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = '#f2f0ea';
    ctx.fillText(text, n.x, ty);
  }
}

// ---------- Hit effect ----------

function burst(at: Point, color: string): Effect {
  const hue = hueFrom(color);
  const parts = Array.from({ length: Math.round(rand(24, 40)) }, () => {
    const angle = Math.random() * TAU;
    const speed = rand(0.06, 0.22);
    return {
      dx: Math.cos(angle) * speed,
      dy: Math.sin(angle) * speed,
      life: rand(420, 620),
      size: rand(1, 2.6),
      color: hsl(hue + rand(-14, 14), 85, rand(62, 80)),
    };
  });
  let t = 0;
  return {
    step(ctx, dt) {
      t += dt;
      ctx.save();
      ctx.globalCompositeOperation = 'lighter';
      for (const p of parts) {
        if (t >= p.life) continue;
        const k = t / p.life;
        // Ease out: particles slow down as they fade.
        const dist = t * (1 - k * 0.5);
        ctx.globalAlpha = 1 - k;
        ctx.fillStyle = p.color;
        ctx.beginPath();
        ctx.arc(at.x + p.dx * dist, at.y + p.dy * dist, p.size * (1 - k * 0.4), 0, TAU);
        ctx.fill();
      }
      if (t < 480) {
        const k = t / 480;
        ctx.globalAlpha = (1 - k) * 0.6;
        ctx.strokeStyle = hsl(hue, 80, 75);
        ctx.lineWidth = 2 * (1 - k) + 0.5;
        ctx.beginPath();
        ctx.arc(at.x, at.y, 6 + k * 56, 0, TAU);
        ctx.stroke();
      }
      ctx.restore();
      return t < 640;
    },
  };
}

export const nightTheme: GalaxyTheme = {
  id: 'night',
  name: '夜空',
  tokens: 'theme-night',
  palette,
  createBackground,
  drawNode,
  burst,
};

registerTheme(nightTheme);
