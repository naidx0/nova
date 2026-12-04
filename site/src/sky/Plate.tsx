import { useEffect, useRef } from 'react';
import { useMode, useReducedMotion } from '@/brand/motion';
import { SKY } from './sky.gen';
import { FRAG, STOPS, VERT } from './shader';

type Mode = 'day' | 'night';
type Layers = 'sky' | 'ridges' | 'both';

export interface RidgeLook {
  /** How many ridges stand, far to near. */
  count: number;
  /** Where the far crest and the near crest sit, as a share of the canvas height from its bottom. */
  top: number;
  bottom: number;
  /** How wide the hills are: higher is more hills across. */
  scale: number;
  seed: number;
  /** A last ridge in the page's own ground colour, so the sky ends in the page. */
  ground: boolean;
}
const RIDGE_DEFAULT: RidgeLook = { count: 4, top: 0.74, bottom: 0.26, scale: 1, seed: 0, ground: false };

/** How the ridges take the sky's own stops: where a crest starts on the ramp and which way it runs downhill. */
const TONE: Record<Mode, { tone: [number, number, number, number]; rim: readonly [number, number, number]; rimK: number; rimW: number }> = {
  day: { tone: [0.47, 0.74, -0.2, 0.5], rim: [1, 1, 1], rimK: 0.55, rimW: 0.05 },
  night: { tone: [0.2, 0.8, 0.3, 0.16], rim: SKY.night.stops[8].slice(1) as unknown as [number, number, number], rimK: 0.75, rimW: 0.022 },
};

interface Draw {
  mode: Mode;
  layers: Layers;
  time: number;
  shift: number;
  lift: number;
  ridges: RidgeLook;
  ground: readonly [number, number, number];
}

/** One compiled sky on one WebGL canvas. */
class SkyGL {
  readonly canvas: HTMLCanvasElement;
  private gl: WebGLRenderingContext;
  private uni = new Map<string, WebGLUniformLocation | null>();
  private prog: WebGLProgram;

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
    if (!gl) throw new Error('no WebGL');
    this.canvas = canvas;
    this.gl = gl;
    const sh = (type: number, src: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? 'shader');
      return s;
    };
    const prog = gl.createProgram()!;
    gl.attachShader(prog, sh(gl.VERTEX_SHADER, VERT));
    gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, FRAG));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog) ?? 'link');
    gl.useProgram(prog);
    this.prog = prog;
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const at = gl.getAttribLocation(prog, 'p');
    gl.enableVertexAttribArray(at);
    gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
  }

  private u(name: string) {
    if (!this.uni.has(name)) this.uni.set(name, this.gl.getUniformLocation(this.prog, name));
    return this.uni.get(name)!;
  }

  draw(w: number, h: number, d: Draw) {
    const { gl } = this;
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    const o = SKY[d.mode];
    const cols = new Float32Array(STOPS * 3);
    const pos = new Float32Array(STOPS);
    for (let i = 0; i < STOPS; i++) {
      const s = o.stops[Math.min(i, o.stops.length - 1)];
      cols.set(s.slice(1), i * 3);
      // Stops past the last one sit beyond the ramp, so they never mix in.
      pos[i] = i < o.stops.length ? s[0] : 1 + (i - o.stops.length + 1);
    }
    const look = TONE[d.mode];
    gl.uniform2f(this.u('uRes'), w, h);
    gl.uniform1f(this.u('uTime'), d.time);
    gl.uniform1f(this.u('uLayers'), d.layers === 'sky' ? 1 : d.layers === 'ridges' ? 2 : 3);
    gl.uniform3fv(this.u('uCol[0]'), cols);
    gl.uniform1fv(this.u('uPos[0]'), pos);
    gl.uniform1f(this.u('uAngle'), (o.angle * Math.PI) / 180);
    gl.uniform1f(this.u('uSwirl'), o.swirl);
    gl.uniform1f(this.u('uSig'), o.sig);
    gl.uniform1f(this.u('uWarp'), o.warp);
    gl.uniform1f(this.u('uStreak'), o.streak);
    gl.uniform1f(this.u('uFine'), o.fine);
    gl.uniform1f(this.u('uT0'), o.t0);
    gl.uniform1f(this.u('uSpan'), o.span);
    gl.uniform1f(this.u('uShift'), d.shift);
    gl.uniform2f(this.u('uCenter'), o.cx, o.cy);
    gl.uniform1f(this.u('uCount'), d.ridges.count);
    gl.uniform1f(this.u('uTop'), d.ridges.top);
    gl.uniform1f(this.u('uBottom'), d.ridges.bottom);
    gl.uniform1f(this.u('uScale'), d.ridges.scale);
    gl.uniform1f(this.u('uSeed'), d.ridges.seed);
    gl.uniform1f(this.u('uLift'), d.lift);
    gl.uniform4f(this.u('uTone'), ...look.tone);
    gl.uniform3f(this.u('uRim'), look.rim[0], look.rim[1], look.rim[2]);
    gl.uniform1f(this.u('uRimK'), look.rimK);
    gl.uniform1f(this.u('uRimW'), look.rimW);
    gl.uniform3f(this.u('uGround'), d.ground[0], d.ground[1], d.ground[2]);
    gl.uniform1f(this.u('uGroundOn'), d.ridges.ground ? 1 : 0);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}

/** Still plates share one renderer: it draws, and each plate keeps a copy. */
let shared: SkyGL | null | undefined;
function still(): SkyGL | null {
  if (shared === undefined) {
    try {
      shared = new SkyGL(document.createElement('canvas'));
    } catch {
      shared = null;
    }
  }
  return shared;
}

// Under the plate while it draws: white by day, and by night the sky's own darkest stop (12/255 in each channel, the last
// band of sky.gen's night), not the page's night (the book's, a step lighter): the ground never seams with that band.
const GROUND: Record<Mode, readonly [number, number, number]> = { day: [1, 1, 1], night: [12 / 255, 12 / 255, 12 / 255] };

interface PlateProps {
  /** Day, night, or whichever the page is in. */
  mode?: Mode | 'page';
  layers?: Layers;
  /** Moves, slowly. A still plate is drawn once. */
  live?: boolean;
  /** Slides the whole blend along its ramp: below zero is bluer, above is warmer. */
  shift?: number;
  ridges?: Partial<RidgeLook>;
  /** Reads how far the ridges are lifted (0 to 1) each frame: scroll, mostly. */
  lift?: () => number;
  /** Where on the clock a still plate is taken. */
  at?: number;
  className?: string;
}

/**
 * A piece of sky in a canvas that fills its box. Without WebGL the canvas stays empty and the box's
 * own background (the book's plate, as a picture) shows instead.
 */
export function Plate({ mode = 'page', layers = 'sky', live = false, shift = 0, ridges, lift, at = 0, className = '' }: PlateProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const page = useMode();
  const reduced = useReducedMotion();
  const m: Mode = mode === 'page' ? (page === 'dark' ? 'night' : 'day') : mode;
  const look = { ...RIDGE_DEFAULT, ...ridges };
  const key = JSON.stringify(look);
  const liftRef = useRef(lift);
  liftRef.current = lift;

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const moving = live && !reduced;
    const dpr = Math.min(window.devicePixelRatio || 1, moving ? 1.25 : 2);
    const state = (time: number): Draw => ({ mode: m, layers, time, shift, lift: liftRef.current?.() ?? 0, ridges: look, ground: GROUND[page === 'dark' ? 'night' : 'day'] });
    const size = () => [Math.max(2, Math.round(canvas.clientWidth * dpr)), Math.max(2, Math.round(canvas.clientHeight * dpr))] as const;

    if (!moving) {
      const paint = () => {
        const gl = still();
        const ctx = canvas.getContext('2d');
        if (!gl || !ctx) return;
        const [w, h] = size();
        gl.draw(w, h, state(at));
        canvas.width = w;
        canvas.height = h;
        ctx.drawImage(gl.canvas, 0, 0);
      };
      paint();
      const ro = new ResizeObserver(paint);
      ro.observe(canvas);
      return () => ro.disconnect();
    }

    let gl: SkyGL;
    try {
      gl = new SkyGL(canvas);
    } catch {
      return;
    }
    let raf = 0;
    let seen = true;
    const t0 = performance.now();
    const frame = () => {
      raf = 0;
      if (!seen) return;
      const [w, h] = size();
      gl.draw(w, h, state(at + (performance.now() - t0) / 1000));
      raf = requestAnimationFrame(frame);
    };
    const io = new IntersectionObserver(([e]) => {
      seen = e.isIntersecting;
      if (seen && !raf) raf = requestAnimationFrame(frame);
    });
    io.observe(canvas);
    raf = requestAnimationFrame(frame);
    return () => {
      io.disconnect();
      cancelAnimationFrame(raf);
    };
    // A live plate and a still one take different contexts, so the canvas is made again when that changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [m, page, layers, live, reduced, shift, key, at]);

  return <canvas ref={ref} key={live && !reduced ? 'live' : 'still'} className={`plate ${className}`} aria-hidden="true" />;
}
