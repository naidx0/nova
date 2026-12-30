// node film.js <a|b|c> <out.mp4> : 60 pictures a second by its own clock. node film.js <a|b|c> <out.png> at=<second> : one moment
const { chromium } = require('playwright'), { spawn } = require('child_process');
(async () => {
  const [way, out, at] = process.argv.slice(2), b = await chromium.launch(), p = await b.newPage({ viewport: { width: 480, height: 860 }, deviceScaleFactor: 2.25 });
  p.on('pageerror', e => { console.error(e.message); process.exitCode = 1; });
  await p.goto(`file://${__dirname}/ways.html?film&way=${way}`); await p.waitForFunction('window.READY', null, { timeout: 5000 });
  if (at) {
    await p.evaluate(at => { for (let t = 0; t < at; t += 1 / 60) draw(t); }, +at.slice(3)); await p.screenshot({ path: out });
  } else {
    const n = Math.round(await p.evaluate('ALL') * 60), f = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', '60', '-c:v', 'mjpeg', '-i', '-', '-c:v', 'libx264', '-preset', 'medium', '-crf', '18', '-pix_fmt', 'yuv420p', '-vf', 'scale=1080:-2', '-movflags', '+faststart', out], { stdio: ['pipe', 'inherit', 'inherit'] });
    for (let i = 0; i < n; i++) { await p.evaluate(t => draw(t), i / 60); if (!f.stdin.write(await p.screenshot({ type: 'jpeg', quality: 96 }))) await new Promise(r => f.stdin.once('drain', r)); }
    f.stdin.end(); await new Promise(r => f.on('close', r)); console.log(out, n);
  }
  await b.close();
})();
