#!/usr/bin/env python3
"""Contact sheet + alpha validation. Run after build.py."""
import os, json
from PIL import Image, ImageDraw, ImageFont
ROOT=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); os.chdir(ROOT)
def F(s):
    for p in ('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',):
        if os.path.exists(p): return ImageFont.truetype(p,s)
    return ImageFont.load_default()
f1,f2,f3=F(26),F(18),F(14)
ST=[('default','DEFAULT (A regular)'),('thinking','THINKING (B think)'),('searching','SEARCHING (C listen)')]
W,H=1500,1080; P=Image.new('RGB',(W,H),'#F4F2F7'); d=ImageDraw.Draw(P)
d.text((40,24),"Sequence Pilot — approved package",fill="#2c2a3a",font=f1)
def put(im,x,y,bg=None):
    im=im.convert('RGBA'); P.paste(im,(x,y),im)
for i,(k,lab) in enumerate(ST):
    x=40+i*480; y=80
    put(Image.open(f'states/{k}/tile/png/pilot-{k}-tile-256.png').resize((300,300),Image.LANCZOS),x,y)
    d.text((x,y+310),lab,fill="#2c2a3a",font=f2)
    xx=x
    for N in (64,48,32,24,16):
        put(Image.open(f'states/{k}/tile/png/pilot-{k}-tile-{N}.png'),xx,y+350+(64-N)); d.text((xx,y+420),str(N),fill="#9a95ad",font=f3); xx+=N+14
    # transparent mark on light & dark
    yy=y+460
    d.rectangle([x,yy,x+200,yy+200],fill="#FFFFFF"); d.rectangle([x+210,yy,x+410,yy+200],fill="#17181C")
    put(Image.open(f'states/{k}/mark/png/pilot-{k}-mark-256.png').resize((160,160),Image.LANCZOS),x+20,yy+20)
    put(Image.open(f'states/{k}/mark-on-dark/png/pilot-{k}-mark-on-dark-256.png').resize((160,160),Image.LANCZOS),x+230,yy+20)
    d.text((x,yy+206),"transparent mark: light bg / dark bg",fill="#9a95ad",font=f3)
    # navbar row
    ny=yy+240
    d.rectangle([x,ny,x+410,ny+48],fill="#FFFFFF"); put(Image.open(f'states/{k}/mark/png/pilot-{k}-mark-32.png'),x+10,ny+8); d.text((x+50,ny+14),"Sequence",fill="#2c2a3a",font=f2)
    d.rectangle([x,ny+56,x+410,ny+104],fill="#17181C"); put(Image.open(f'states/{k}/mark-on-dark/png/pilot-{k}-mark-on-dark-32.png'),x+10,ny+64); d.text((x+50,ny+70),"Sequence",fill="#EDEAF4",font=f2)
d.text((40,H-40),"Tiles 64-16 are the optical small assets drawn at size (1x). Marks have no tile, background or shadow; eye openings are true transparent holes.",fill="#8a8599",font=f3)
P.save('contact-sheet.png')
# zoom diagnostic of small sizes (nearest-neighbour) for review only
Z=Image.new('RGB',(1500,420),'#F4F2F7'); dz=ImageDraw.Draw(Z)
for i,(k,lab) in enumerate(ST):
    x=30+i*490; dz.text((x,10),lab+" — 16/24/32 tile & mark, nearest x5",fill="#2c2a3a",font=f3); xx=x
    for N in (16,24,32):
        for j,kind in enumerate(('tile','mark')):
            im=Image.open(f'states/{k}/{kind}/png/pilot-{k}-{kind}-{N}.png').convert('RGBA').resize((N*5,N*5),Image.NEAREST)
            Z.paste(im,(xx,40+j*180),im)
        xx+=N*5+12
Z.save('src/_review-small-zoom.png')
# alpha checks
chk={}
for k,_ in ST:
    for N in (16,24,32,48,64,128,256,512,1024):
        m=Image.open(f'states/{k}/mark/png/pilot-{k}-mark-{N}.png'); t=Image.open(f'states/{k}/tile/png/pilot-{k}-tile-{N}.png')
        a=m.getchannel('A'); px=a.load()
        hist=a.histogram(); n=N*N
        chk[f'{k}-mark-{N}']={'mode':m.mode,'corner_alpha':px[0,0],'transparent_pct':round(100*hist[0]/n,1),'opaque_pct':round(100*hist[255]/n,1)}
        chk[f'{k}-tile-{N}']={'mode':t.mode,'corner_alpha':t.getchannel('A').load()[0,0],'center_alpha':t.getchannel('A').load()[N//2,N//2]}
sq=Image.open('platform/ios/pilot-default-ios-square-1024.png'); chk['ios-square-1024']={'mode':sq.mode,'min_alpha':sq.getchannel('A').getextrema()[0]}
json.dump(chk,open('validation-alpha.json','w'),indent=1); print('ok')
