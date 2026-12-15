import { useEffect, useRef } from 'react';

// Ordered dithering keeps the ink pattern anchored as the lens crosses the print.
const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const threshold = (x: number, y: number) => (bayer[(y % 4) * 4 + x % 4] + .5) / 16;

export function FlightPrint() {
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
      const width = canvas.width = Math.max(360, Math.round(canvas.clientWidth * .78));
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
      const blue = ink('color'), paper = ink('--paper');
      for (let i = 0; i < width * height; i++) {
        const light = pixels[i * 4 + 1];
        const density = Math.pow(Math.max(0, light - 14) / 192, .52);
        pixels.set(density > threshold(i % width, Math.floor(i / width)) ? blue : paper, i * 4);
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
  }, []);
  return (
    <figure className="flight-print">
      <canvas ref={ref} role="img" aria-label="Kite hovering just above the landing pad in the simulator" />
      <figcaption><span>KITE / F042</span><span>ALT 0.40 M</span></figcaption>
    </figure>
  );
}

export function Signature({ mode, moving }: { mode: string; moving: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const style = getComputedStyle(canvas);
    const color = style.getPropertyValue(mode === 'dark' ? '--paper' : '--ink');
    const accent = style.getPropertyValue(mode === 'dark' ? '--sky' : 'color');
    const dots: { x: number; y: number; size: number }[] = [];
    let frame = 0, pitch = 0, strength = 0, target = 0, x = 0, y = 0;
    function paint() {
      if (!ctx) return;
      frame = 0;
      strength += (target - strength) * .22;
      if (Math.abs(target - strength) < .005) strength = target;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      for (const dot of dots) {
        const dx = dot.x - x, dy = dot.y - y;
        const influence = strength * Math.max(0, 1 - Math.hypot(dx, dy) / (pitch * 23)) ** 2;
        const side = dot.size * (1 + influence * .4);
        ctx.fillStyle = influence > .12 ? accent : color;
        ctx.fillRect(dot.x + dx * influence - side / 2, dot.y + (dy - 2 * pitch) * influence - side / 2, side, side);
      }
      if (strength !== target) frame = requestAnimationFrame(paint);
    }
    function sample() {
      if (!ctx || !canvas.clientWidth) return;
      const ratio = Math.min(devicePixelRatio, 2);
      const width = canvas.width = Math.round(canvas.clientWidth * ratio);
      const height = canvas.height = Math.round(canvas.clientHeight * ratio);
      pitch = Math.max(width / 165, ratio * 2.45);
      ctx.font = '560 ' + height * 1.6 + 'px ' + style.getPropertyValue('--desktop');
      ctx.letterSpacing = -height * .1 + 'px';
      const metrics = ctx.measureText('nova');
      ctx.fillText('nova', 0, (height + metrics.actualBoundingBoxAscent - metrics.actualBoundingBoxDescent) / 2, width);
      const mask = ctx.getImageData(0, 0, width, height).data;
      dots.length = 0;
      for (let row = 0; row * pitch < height; row++) {
        for (let col = 0; col * pitch < width; col++) {
          const x = (col + .5) * pitch, y = (row + .5) * pitch;
          const density = mask[(Math.floor(y) * width + Math.floor(x)) * 4 + 3] / 255;
          const grain = threshold(col, row);
          if (density > grain) dots.push({ x, y, size: pitch * (.75 + .18 * grain - .28 * y / height) });
        }
      }
      cancelAnimationFrame(frame);
      paint();
    }
    const link = canvas.parentElement!;
    function point(event: PointerEvent | FocusEvent) {
      if (!moving || (event.type === 'focus' && !link.matches(':focus-visible'))) return;
      const box = canvas.getBoundingClientRect();
      x = event instanceof PointerEvent ? (event.clientX - box.left) * canvas.width / box.width : canvas.width / 2;
      y = event instanceof PointerEvent ? (event.clientY - box.top) * canvas.height / box.height : canvas.height / 2;
      target = 1;
      if (!frame) frame = requestAnimationFrame(paint);
    }
    function release() {
      target = 0;
      if (!frame && strength) frame = requestAnimationFrame(paint);
    }
    const observer = new ResizeObserver(sample);
    observer.observe(canvas);
    let disposed = false;
    void document.fonts.ready.then(() => { if (!disposed) sample(); });
    link.addEventListener('pointermove', point);
    link.addEventListener('pointerleave', release);
    link.addEventListener('focus', point);
    link.addEventListener('blur', release);
    return () => {
      disposed = true;
      observer.disconnect();
      cancelAnimationFrame(frame);
      link.removeEventListener('pointermove', point);
      link.removeEventListener('pointerleave', release);
      link.removeEventListener('focus', point);
      link.removeEventListener('blur', release);
    };
  }, [mode, moving]);
  return <a className="signature" href="#top" aria-label="Nova, back to top"><canvas ref={ref} aria-hidden="true" /></a>;
}
