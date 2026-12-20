import { useEffect, useRef } from 'react';

// Ordered dithering keeps the ink pattern anchored as the lens crosses the print.
const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const threshold = (x: number, y: number) => (bayer[(y % 4) * 4 + x % 4] + .5) / 16;

export function FlightPrint({ dark }: { dark: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return;
    const frame = new Image();
    let print: ImageData | undefined;
    let crop = 0;
    const draw = () => {
      if (!frame.naturalWidth || !canvas.clientWidth) return;
      const width = canvas.width = Math.max(360, Math.round(canvas.clientWidth * 1.2));
      const height = canvas.height = Math.round(width * canvas.clientHeight / canvas.clientWidth);
      const scale = width / frame.naturalWidth;
      crop = height / 2 - frame.naturalHeight * scale * .49;
      ctx.drawImage(frame, 0, crop, width, frame.naturalHeight * scale);
      print = ctx.getImageData(0, 0, width, height);
      const pixels = print.data;
      const style = getComputedStyle(canvas);
      function ink(token: string) {
        ctx!.fillStyle = style.getPropertyValue(token);
        ctx!.fillRect(0, 0, 1, 1);
        return ctx!.getImageData(0, 0, 1, 1).data;
      }
      const foreground = ink(dark ? '--paper' : 'color'), paper = ink(dark ? '--ink' : '--paper');
      for (let i = 0; i < width * height; i++) {
        const light = pixels[i * 4 + 1];
        const density = Math.pow(Math.max(0, light - 17) / 235, .64);
        pixels.set(density > threshold(i % width, Math.floor(i / width)) ? foreground : paper, i * 4);
      }
      ctx.putImageData(print, 0, 0);
    };
    const reset = () => { if (print) ctx.putImageData(print, 0, 0); };
    function inspect(e: PointerEvent) {
      if (!ctx || !print) return;
      reset();
      const scale = canvas.width / canvas.clientWidth;
      ctx.save();
      ctx.beginPath();
      ctx.arc(e.offsetX * scale, e.offsetY * scale, Math.min(106 * scale, canvas.height * .41), 0, Math.PI * 2);
      ctx.clip();
      ctx.drawImage(frame, 0, crop, canvas.width, frame.naturalHeight * canvas.width / frame.naturalWidth);
      ctx.restore();
    }
    const observer = new ResizeObserver(draw);
    observer.observe(canvas);
    frame.onload = draw;
    frame.src = '/desktop/hover.jpg';
    canvas.addEventListener('pointermove', inspect);
    canvas.addEventListener('pointerdown', inspect);
    canvas.addEventListener('pointerleave', reset);
    return () => {
      observer.disconnect();
      frame.onload = null;
      canvas.removeEventListener('pointermove', inspect);
      canvas.removeEventListener('pointerdown', inspect);
      canvas.removeEventListener('pointerleave', reset);
    };
  }, [dark]);
  return (
    <figure className="flight-print">
      <canvas ref={ref} role="img" aria-label="Kite hovering just above the landing pad in the simulator" />
      <figcaption><span>KITE / F042</span><span>ALT 0.40 M</span></figcaption>
    </figure>
  );
}

// The NOVA letters in a 400 by 108 drafting grid; the small pages draw the same path as an SVG.
export const wordmark = [
  'M12 88V20H30L74 62V20H92V88H74L30 46V88Z',
  'M121 20H177L191 34V74L177 88H121L107 74V34Z M131 36H167L173 42V66L167 72H131L125 66V42Z',
  'M199 20H220L246 68L272 20H293L256 88H236Z',
  'M288 88L326 20H350L388 88H367L360 75H316L309 88Z M324 60H352L338 34Z',
].join(' ');

export function Signature({ mode, moving, compact = false }: { mode: string; moving: boolean; compact?: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return;
    const style = getComputedStyle(canvas);
    const color = style.getPropertyValue(mode === 'dark' ? '--paper' : '--ink');
    const accent = style.getPropertyValue('color');
    // Draw the letter outlines and construction lines in the same 400-unit drafting grid.
    const glyphs = new Path2D(wordmark);
    let frame = 0, strength = 0, target = 0, x = 0, y = 0;
    function paint() {
      if (!ctx) return;
      frame = 0;
      strength += (target - strength) * .24;
      if (Math.abs(strength - target) < .005) strength = target;
      ctx.setTransform(canvas.width / 400, 0, 0, canvas.height / 108, 0, 0);
      ctx.clearRect(0, 0, 400, 108);
      if (compact) {
        ctx.fillStyle = color;
        ctx.fill(glyphs, 'evenodd');
        return;
      }
      ctx.strokeStyle = color;
      ctx.lineWidth = .45;
      ctx.globalAlpha = .35;
      ctx.beginPath();
      for (const line of [20, 54, 88]) { ctx.moveTo(2, line); ctx.lineTo(398, line); }
      for (const line of [12, 92, 107, 191, 246, 338, 388]) { ctx.moveTo(line, 9); ctx.lineTo(line, 99); }
      ctx.stroke();
      ctx.globalAlpha = 1;
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.2;
      ctx.stroke(glyphs);
      ctx.save();
      ctx.clip(glyphs, 'evenodd');
      ctx.globalAlpha = .67;
      ctx.beginPath();
      for (let i = -100; i < 400; i += 3) { ctx.moveTo(i, 108); ctx.lineTo(i + 108, 0); }
      ctx.stroke();
      if (strength) {
        ctx.globalAlpha = strength;
        ctx.fillStyle = accent;
        ctx.beginPath();
        ctx.arc(x, y, 58 * strength, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
      if (strength) {
        ctx.strokeStyle = accent;
        ctx.globalAlpha = strength;
        ctx.lineWidth = .7;
        ctx.beginPath();
        ctx.moveTo(x, 3); ctx.lineTo(x, 105);
        ctx.moveTo(0, y); ctx.lineTo(400, y);
        ctx.stroke();
      }
      if (strength !== target) frame = requestAnimationFrame(paint);
    }
    function sample() {
      const ratio = Math.min(devicePixelRatio, 2);
      canvas.width = Math.round(canvas.clientWidth * ratio);
      canvas.height = Math.round(canvas.clientHeight * ratio);
      cancelAnimationFrame(frame);
      paint();
    }
    const link = canvas.parentElement!;
    function point(event: PointerEvent | FocusEvent) {
      if (!moving || (event.type === 'focus' && !link.matches(':focus-visible'))) return;
      const box = canvas.getBoundingClientRect();
      x = event instanceof PointerEvent ? (event.clientX - box.left) * 400 / box.width : 200;
      y = event instanceof PointerEvent ? (event.clientY - box.top) * 108 / box.height : 54;
      target = 1;
      if (!frame) frame = requestAnimationFrame(paint);
    }
    function release() {
      target = 0;
      if (!frame && strength) frame = requestAnimationFrame(paint);
    }
    const observer = new ResizeObserver(sample);
    observer.observe(canvas);
    sample();
    if (!moving) return () => observer.disconnect();
    link.addEventListener('pointermove', point);
    link.addEventListener('pointerleave', release);
    link.addEventListener('focus', point);
    link.addEventListener('blur', release);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      link.removeEventListener('pointermove', point);
      link.removeEventListener('pointerleave', release);
      link.removeEventListener('focus', point);
      link.removeEventListener('blur', release);
    };
  }, [mode, moving, compact]);
  if (compact) return <a href="/" className="lockup" aria-label="Nova"><span aria-hidden="true" /><canvas ref={ref} aria-hidden="true" /></a>;
  return <a className="signature" href="#top" aria-label="Nova, back to top"><canvas ref={ref} aria-hidden="true" /></a>;
}
