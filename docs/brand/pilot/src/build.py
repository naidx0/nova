#!/usr/bin/env python3
"""Regenerate the approved Sequence Pilot brand package.
Requires: python3, cairosvg, pillow.   Usage: python3 src/build.py   (run from package root or src/)"""
import os, json, struct, io, sys, hashlib
HERE=os.path.dirname(os.path.abspath(__file__)); ROOT=os.path.dirname(HERE); sys.path.insert(0,HERE)
from pilot import *
from PIL import Image
os.chdir(ROOT)
STATES={'default':('A','listen'),'thinking':('B','think'),'searching':('C','listen')}
EXTRAS=[(o,s) for o in 'ABC' for s in ('listen','think')]
SIZES=[16,24,32,48,64,128,256,512,1024]
DARK_INK="#DAD3EA"
def mk(p): os.makedirs(p,exist_ok=True)
def save_svg(path,svg): mk(os.path.dirname(path)); open(path,'w').write(svg)
def save_png(path,svg,N,ss=True):
    mk(os.path.dirname(path)); im=render(svg,N*2).resize((N,N),Image.LANCZOS) if (ss and N>=128) else render(svg,N)
    assert im.size==(N,N); im.save(path,optimize=True); return im
def tile_svg(o,s,N,square=False):
    # N>=128: master vector (with restrained shadow + soft socket). N<=64: optical small asset drawn at N.
    if N>=128: return master(o,s,N=N,tile=True,square=square)[0],None
    svg,walls=small(o,s,N,tile=True,square=square); return svg,walls
report={'states':{},'checks':[]}
for name,(o,s) in STATES.items():
    r=report['states'][name]={'source':f'{o}-{s}','tile_eye_min_wall_px':{},'mark_eye_min_wall':{}}
    base=f'states/{name}'
    save_svg(f'{base}/svg/pilot-{name}-tile-master.svg',master(o,s)[0])
    save_svg(f'{base}/svg/pilot-{name}-mark.svg',mark(o,s,1024)[0])
    save_svg(f'{base}/svg/pilot-{name}-mark-on-dark.svg',mark(o,s,1024,color=DARK_INK)[0])
    for N in SIZES:
        svg,w=tile_svg(o,s,N); save_svg(f'{base}/tile/svg/pilot-{name}-tile-{N}.svg',svg); save_png(f'{base}/tile/png/pilot-{name}-tile-{N}.png',svg,N)
        if w is not None: r['tile_eye_min_wall_px'][N]=w
        for col,tag in ((INK,'mark'),(DARK_INK,'mark-on-dark')):
            svg,w=mark(o,s,N,color=col); save_svg(f'{base}/{tag}/svg/pilot-{name}-{tag}-{N}.svg',svg); save_png(f'{base}/{tag}/png/pilot-{name}-{tag}-{N}.png',svg,N)
            if tag=='mark': r['mark_eye_min_wall'][N]=w
# full-bleed square (no rounded corners) for platforms that apply their own mask (iOS AppIcon, Android adaptive foreground backgrounds)
for N in (1024,512,180,167,152,120):
    svg=master('A','listen',N=max(N,128),tile=True,square=True)[0]
    save_png(f'platform/ios/pilot-default-ios-square-{N}.png',svg,N)
save_svg('platform/ios/pilot-default-ios-square-1024.svg',master('A','listen',tile=True,square=True)[0])
# web
web='platform/web'; mk(web)
for N,fn in ((180,'apple-touch-icon.png'),(192,'icon-192.png'),(512,'icon-512.png')):
    save_png(f'{web}/{fn}',master('A','listen',N=N,tile=True,square=(fn=='apple-touch-icon.png'))[0],N)
save_svg(f'{web}/favicon.svg',open('states/default/svg/pilot-default-mark.svg').read())
def ico(path,pngs):
    data=[open(p,'rb').read() for p in pngs]; sizes=[Image.open(p).size[0] for p in pngs]
    hdr=struct.pack('<HHH',0,1,len(data)); off=6+16*len(data); ent=b''
    for d,s in zip(data,sizes):
        ent+=struct.pack('<BBBBHHII',s if s<256 else 0,s if s<256 else 0,0,0,1,32,len(d),off); off+=len(d)
    open(path,'wb').write(hdr+ent+b''.join(data))
ico(f'{web}/favicon.ico',[f'states/default/tile/png/pilot-default-tile-{N}.png' for N in (16,24,32,48,64)])
ico(f'{web}/favicon-mark.ico',[f'states/default/mark/png/pilot-default-mark-{N}.png' for N in (16,24,32,48,64)])
# windows .ico (tile) up to 256
mk('platform/windows'); ico('platform/windows/pilot-default.ico',[f'states/default/tile/png/pilot-default-tile-{N}.png' for N in (16,24,32,48,64,128,256)])
# macOS .icns (PNG entries). macOS Big Sur+ grid: body ~824/1024 centered with transparent margin.
mk('platform/macos'); ic=[]
for N in (16,32,64,128,256,512,1024):
    if N>=128:
        body=round(N*824/1024); svg=master('A','listen',N=body,tile=True)[0]
        im=Image.new('RGBA',(N,N),(0,0,0,0)); t=render(svg,body*2).resize((body,body),Image.LANCZOS); im.paste(t,((N-body)//2,(N-body)//2),t)
    else:
        im=Image.open(f'states/default/tile/png/pilot-default-tile-{N}.png')   # optical small asset, full tile
    p=f'platform/macos/pilot-default-macos-{N}.png'; im.save(p,optimize=True); ic.append((N,p))
TYPES={16:[b'icp4'],32:[b'icp5',b'ic11'],64:[b'icp6',b'ic12'],128:[b'ic07'],256:[b'ic08',b'ic13'],512:[b'ic09',b'ic14'],1024:[b'ic10']}
body=b''
for N,p in ic:
    d=open(p,'rb').read()
    for t in TYPES[N]: body+=t+struct.pack('>I',len(d)+8)+d
open('platform/macos/pilot-default.icns','wb').write(b'icns'+struct.pack('>I',len(body)+8)+body)
# extras: all six eye options
for o,s in EXTRAS:
    tag=f'{o}-{s}'; base=f'extras/{tag}'
    save_svg(f'{base}/pilot-{tag}-tile-master.svg',master(o,s)[0]); save_svg(f'{base}/pilot-{tag}-mark.svg',mark(o,s,1024)[0])
    for N in (32,64,256,1024):
        svg,_=tile_svg(o,s,N); save_png(f'{base}/pilot-{tag}-tile-{N}.png',svg,N)
        svg,_=mark(o,s,N); save_png(f'{base}/pilot-{tag}-mark-{N}.png',svg,N)
# morph-ready eye metadata (mark-local units, center of circle = 0,0; 64 pts per eye, top-most first, clockwise)
meta={'units':'mark-local; slices drawn as round-capped segments of width th, eyes are holes in the middle slice',
      'angle_deg':ANG,'slice_thickness':TH,'pitch':PITCH,'circle_radius':RAD,
      'slices':[{'name':b['n'],'p0':[round(v,3) for v in b['p0']],'p1':[round(v,3) for v in b['p1']],'width':b['t']} for b in bands()],
      'states':{}}
for name,(o,s) in list(STATES.items())+[(f'extra-{o}-{s}',(o,s)) for o,s in EXTRAS]:
    E=[resample(e,64) for e in eyes(o,s)]
    meta['states'][name]={'source':f'{o}-{s}','eyes':[[[round(x,3),round(y,3)] for x,y in e] for e in E],
        'eye_path_d':["M"+" L".join(f"{x:.2f},{y:.2f}" for x,y in e)+" Z" for e in E]}
json.dump(meta,open('states/pilot-states.json','w'),indent=1)
json.dump(report,open('validation-build.json','w'),indent=1)
print('built')
