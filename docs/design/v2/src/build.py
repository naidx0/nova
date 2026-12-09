import base64, json, re, os
R=os.environ.get('NOVA_REPO','../../../..'); S=os.environ['PKGS']; H='.'
def b64(p): return base64.b64encode(open(p,'rb').read()).decode()
fonts = f"""@font-face{{font-family:'Geist';src:url(data:font/woff2;base64,{b64(S+'/r4/npm/node_modules/geist/dist/fonts/geist-sans/Geist-Variable.woff2')}) format('woff2');font-weight:100 900;font-display:block}}
@font-face{{font-family:'Geist Mono';src:url(data:font/woff2;base64,{b64(R+'/site/public/fonts/geist-mono-latin-wght-normal.woff2')}) format('woff2');font-weight:100 900;font-display:block}}"""
icons = json.load(open(H+'/icons.json')); shapes = json.load(open(H+'/shapes.json')); compare = json.load(open(H+'/compare.json'))
css = ''.join(open(f'{H}/{f}').read() for f in ['base6.css','app6.css','pages6.css','app7.css','app8.css','app9.css'])
app = 'const NB = (() => {\n' + open(H+'/app9a.js').read() + '\n' + open(H+'/reuse6.js').read() + '\n' + open(H+'/app9b.js').read()
js = ''.join([open(H+'/data7.js').read(), '\n', open(H+'/kit8.js').read(), '\n', app, '\n', open(H+'/pages9.js').read(), '\n', open(H+'/boot9.js').read()])
open(H+'/all.js','w').write('const ICONS={},SHAPES={},COMPARE={};\n'+js)
html = open(H+'/shell.html').read().replace('/*FONTS*/', fonts).replace('/*CSS*/', css)
html = html.replace('<script>/*JS*/</script>', '<script>const ICONS=' + json.dumps(icons) + ';const SHAPES=' + json.dumps(shapes) + ';const COMPARE=' + json.dumps(compare) + ';\n' + js + '</script>')
assert '\u00b7' not in html and '\\u00B7' not in html.upper().replace('\\U00B7','\\u00B7') and '&middot;' not in html, 'middle dot found'
os.makedirs(H+'/dist', exist_ok=True)
open(H+'/dist/index.html','w').write(html)
used = set(re.findall(r"ic\('([a-z0-9-]+)'", js)) | set(re.findall(r"ic\([a-z.]+\[\d\], *\d+\)", '')) | set(v for v in re.findall(r"'([a-z]+)'\]", js))
named = set(re.findall(r"ic\('([a-z0-9-]+)'", js))
for arr in re.findall(r"\[(?:'[^']*', ){2,3}'([a-z]+)'(?:, '[^']*')?\]", js): named.add(arr)
print('ok', len(html)//1024, 'KB; missing icons:', sorted(n for n in named if n not in icons))
