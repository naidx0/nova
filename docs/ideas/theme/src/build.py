"""NOVA=<checkout> WINDOW=<picture of Nova's window> python3 build.py: makes ../final.html, one file that needs nothing else."""
import base64, json, math, os, re
here = os.path.dirname(os.path.abspath(__file__)); nova = os.environ['NOVA']
def read(*f): return open(os.path.join(*f), encoding='utf8').read()
def data(f, kind): return f'data:{kind};base64,' + base64.b64encode(open(f, 'rb').read()).decode()
def svg(f): return read(nova, f + '.svg').strip().replace('<svg ', '<svg fill="currentColor" ' if 'services/' in f else '<svg ', 1)
W = 'window/icons/'
IC = {k: svg(f) for k, f in dict(mail=W+'carbon/email', search=W+'carbon/search', x=W+'carbon/close', plug=W+'carbon/plug', chat=W+'own/chat-new', settings=W+'own/settings', usage=W+'own/usage', folder=W+'own/folder', macbook=W+'own/macbook', cell=W+'own/cell', claude=W+'claude', codex=W+'codex', grok=W+'grok', antigravity=W+'antigravity', omp=W+'omp', linear=W+'services/linear', notion=W+'services/notion', github=W+'services/github', slack=W+'services/slack', figma=W+'services/figma', sentry=W+'services/sentry', clock='assets/icons/clock').items()}
d = ''.join(('L' if a else 'M') + ' '.join(f'{10 + (9.55 + .32 * math.cos(math.radians(8 * a))) * f(math.radians(a)):.2f}' for f in (math.cos, math.sin)) for a in range(0, 360, 4))
IC['face'] = f'<svg viewBox="0 0 20 20"><path d="{d}z" fill="#f5f5f5"/><path d="M7.6 8v3.4M12.4 8v3.4" stroke="#0b0b0b" stroke-width="1.9" stroke-linecap="round"/></svg>'
tokens = re.sub(r'/\*[\s\S]*?\*/', '', '\n'.join(read(nova, 'window/src', f) for f in ('tokens.css', 'looks.css')))
page = f"""<!doctype html><html lang="en"><head><meta charset="utf-8"><title>One theme</title><style>@font-face{{font-family:Geist;src:url({data(nova + '/assets/fonts/Geist.woff2', 'font/woff2')});font-weight:100 900}}
{tokens}
{read(here, 'ground.css')}
{read(here, 'page.css')}
{read(here, 'scenes.css')}</style></head><body><script>const IC={json.dumps(IC)}, ICON={json.dumps(dict(today=data(here + '/icon-today.png', 'image/png'), rise=data(here + '/icon-rise.png', 'image/png')))}, WINDOW={json.dumps(data(os.environ['WINDOW'], 'image/jpeg'))}, STAR='<img src="'+ICON.today+'" style="width:26px;height:26px">'
{read(here, 'members.js')}
{read(here, 'gathers.js')}
{read(here, 'ribbon.js')}
{read(here, 'rise.js')}
{read(here, 'scenes.js')}</script></body></html>
"""
open(os.path.join(here, '../final.html'), 'w', encoding='utf8').write(page)
