// node film.js <way> <out.mp4> [fps] | node film.js <way> <out.png> at=<second>
const { chromium } = require('playwright'); const { spawn } = require('child_process');
(async () => {
  const [way, out, x] = process.argv.slice(2); const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 480, height: 760 }, deviceScaleFactor: 2.25 });
  p.on('pageerror', e => { console.error('PAGE', e.message); process.exitCode = 1 });
  await p.goto('file://' + __dirname + '/ways.html?film&way=' + way); await p.waitForFunction('window.READY');
  if (out.endsWith('.png')) { const at = +x.split('=')[1]; await p.evaluate(at => { for (let t = Math.max(0, at - 2); t < at; t += 1 / 60) draw(t); draw(at) }, at); await p.screenshot({ path: out }); await b.close(); return }
  const fps = +(x || 60), all = await p.evaluate('ALL'), n = Math.round(all * fps);
  const f = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', String(fps), '-c:v', 'mjpeg', '-i', '-', '-c:v', 'libx264', '-preset', 'medium', '-crf', '17', '-pix_fmt', 'yuv420p', '-vf', 'scale=1080:-2', '-movflags', '+faststart', out], { stdio: ['pipe', 'inherit', 'inherit'] });
  for (let i = 0; i < n; i++) { await p.evaluate(([t, d]) => draw(t, d), [i / fps, 1 / fps]); const s = await p.screenshot({ type: 'jpeg', quality: 96 }); if (!f.stdin.write(s)) await new Promise(r => f.stdin.once('drain', r)) }
  f.stdin.end(); await new Promise(r => f.on('close', r)); await b.close(); console.log(out, n)
})();
