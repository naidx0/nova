# Port the Hugeicons free set (MIT, @hugeicons/core-free-icons 4.4.0) onto the kit's grids: 20 at stroke 1.25 (the
# nav family), 14 at 1.25 and 12 at 1 for the sharp cuts, and the chat box's `.box` cuts at 1.5. Coordinates scale by size/24; no arcs in the ported paths.
import re, os, sys
# Usage: npm pack @hugeicons/core-free-icons@4.4.0, untar it, then: python3 port.py <package>/dist/esm assets/icons
PKG = sys.argv[1]
SCALED = ('cx', 'cy', 'r', 'x', 'y', 'width', 'height', 'rx', 'ry', 'x1', 'x2', 'y1', 'y2')
def num(v, k): return f'{float(v) * k:.3f}'.rstrip('0').rstrip('.')
def port(name, size, sw):
    js = open(f'{PKG}/{name}.js').read()
    k = size / 24
    out = []
    for tag, attrs in re.findall(r'\["(\w+)", \{([^}]*)\}\]', js):
        kv = dict(re.findall(r'(\w+): "([^"]*)"', attrs))
        if tag not in ('path', 'circle', 'rect', 'line', 'ellipse'):
            raise SystemExit(f'{name}: unsupported <{tag}>')
        a = {}
        if 'd' in kv:
            if re.search(r'[Aa]', kv['d']): raise SystemExit(f'{name}: arc')
            a['d'] = re.sub(r'-?\d*\.?\d+(?:e-?\d+)?', lambda m: num(m.group(0), k), kv['d'])
        for key in SCALED:
            if key in kv: a[key] = num(kv[key], k)
        if kv.get('fill') == 'currentColor': a['fill'] = 'currentColor'; a['stroke'] = 'none'
        out.append(f'<{tag} ' + ' '.join(f'{x}="{y}"' for x, y in a.items()) + '/>')
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}" fill="none" '
            f'stroke="currentColor" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round">' + ''.join(out) + '</svg>\n')
icons = sys.argv[2]
for line in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'map.txt')):
    ours, theirs = line.split()
    open(f'{icons}/{ours}.svg', 'w').write(port(theirs, 20, '1.25'))
    for size, sw in ((14, '1.25'), (12, '1')):
        p = f'{icons}/{ours}.{size}.svg'
        if os.path.exists(p): open(p, 'w').write(port(theirs, size, sw))
    # Review 12 (BRAND 16): the chat box's plus, mic, arrow-up and stop draw at 1.5 on the 20 grid.
    p = f'{icons}/{ours}.box.svg'
    if os.path.exists(p): open(p, 'w').write(port(theirs, 20, '1.5'))
print('ok')
