import math, io, json, cairosvg
from PIL import Image
BG="#DAD3EA"; INK="#343648"; CORE="#F4F1FA"; APPBG="#FFFFFF"
ANG=-45.0
# shared geometry (thickened middle ONCE for all): outer 52, mid 76, gap 12 -> pitch 76; circle R=110 (source chord rule)
TH={'top':52,'mid':76,'bot':52}; PITCH=76; RAD=110
def R(x,y,a):
    a=math.radians(a); return x*math.cos(a)-y*math.sin(a), x*math.sin(a)+y*math.cos(a)
def bands(th=TH,pitch=PITCH,rad=RAD):
    out=[]
    for n,yc in (('top',-pitch),('mid',0),('bot',pitch)):
        L=2*math.sqrt(max(0,rad*rad-yc*yc)); t=th[n]; h=max(0,L/2-t/2)
        out.append(dict(n=n,t=t,L=L,p0=R(-h,yc,ANG),p1=R(h,yc,ANG)))
    return out
# ---------- eye shape generators (eye-local: x across, y along eye axis, top = -y) ----------
def pill(w,h,taper=.86,n=36):
    r1=w/2; r2=w/2*taper; c1=-h/2+r1; c2=h/2-r2; p=[]
    for i in range(n+1): a=math.pi+math.pi*i/n; p.append((r1*math.cos(a),c1+r1*math.sin(a)))
    for i in range(n+1): a=math.pi*i/n; p.append((r2*math.cos(a),c2+r2*math.sin(a)))
    return p
def catmull(pts,n=14):
    out=[]; N=len(pts)
    for i in range(N):
        p0,p1,p2,p3=pts[i-1],pts[i],pts[(i+1)%N],pts[(i+2)%N]
        for k in range(n):
            t=k/n; t2=t*t; t3=t2*t
            out.append(tuple(.5*((2*p1[j])+(-p0[j]+p2[j])*t+(2*p0[j]-5*p1[j]+4*p2[j]-p3[j])*t2+(-p0[j]+3*p1[j]-3*p2[j]+p3[j])*t3) for j in (0,1)))
    return out
def handcut(w,h,side=1,squint=1.0):
    # intentional gouge-cut eye: straight inner edge, one confident curved outer stroke, soft point at the base
    hw=w/2; hh=h/2*squint; s=side
    ctrl=[(-s*hw*.55,-hh*.92),(-s*hw*.05,-hh),(s*hw*.70,-hh*.62),(s*hw*1.0,hh*.02),(s*hw*.62,hh*.66),(-s*hw*.10,hh),(-s*hw*.48,hh*.70),(-s*hw*.62,hh*.0)]
    return catmull(ctrl)
def clip_half(poly,a,b,c):  # keep a*x+b*y+c>=0
    out=[]
    for i in range(len(poly)):
        P,Q=poly[i],poly[(i+1)%len(poly)]
        fp=a*P[0]+b*P[1]+c; fq=a*Q[0]+b*Q[1]+c
        if fp>=0: out.append(P)
        if (fp>=0)!=(fq>=0):
            t=fp/(fp-fq); out.append((P[0]+t*(Q[0]-P[0]),P[1]+t*(Q[1]-P[1])))
    return out
def smooth(poly,it=6):
    for _ in range(it):
        n=len(poly); poly=[((poly[i-1][0]+2*poly[i][0]+poly[(i+1)%n][0])/4,(poly[i-1][1]+2*poly[i][1]+poly[(i+1)%n][1])/4) for i in range(n)]
    return poly
def lidded(w,h,lid,lidang=0):
    # pill under a gently curved lid line (crown lower at the outer corner), corners softened
    p=pill(w,h,n=90); y0=-h/2+lid*h; ta=math.tan(math.radians(lidang)); k=0.9/w
    dense=[]
    for i in range(len(p)):
        P,Q=p[i],p[(i+1)%len(p)]
        for j in range(4): dense.append((P[0]+(Q[0]-P[0])*j/4,P[1]+(Q[1]-P[1])*j/4))
    lidf=lambda x: y0+ta*x+k*x*x
    out=[(x,lidf(x)) if y<lidf(x) else (x,y) for x,y in dense]
    return smooth(out,70)
def place(eyepts,u,v,phi):
    out=[]
    for x,y in eyepts:
        x,y=R(x,y,phi); out.append(R(x+u,y+v,ANG))
    return out
def screen_lid(poly,lid,ang):
    # eyelid edge drawn in SCREEN space: near-horizontal, gently arched, outer end slightly lower
    dense=[]
    for i in range(len(poly)):
        P,Q=poly[i],poly[(i+1)%len(poly)]
        for j in range(4): dense.append((P[0]+(Q[0]-P[0])*j/4,P[1]+(Q[1]-P[1])*j/4))
    xs=[p[0] for p in dense]; ys=[p[1] for p in dense]; cx=(min(xs)+max(xs))/2; w=max(xs)-min(xs)
    y0=min(ys)+lid*(max(ys)-min(ys)); ta=math.tan(math.radians(-ang)); k=0.28/w
    lidf=lambda x: y0+ta*(x-cx)+k*(x-cx)**2
    out=[(x,lidf(x)) if y<lidf(x) else (x,y) for x,y in dense]
    return smooth(out,40)
# ---------- proposals ----------
def eyes(opt,state='listen',scale=1.0):
    s=scale
    if opt=='A':  # sculpted head-turn: near eye bigger, pair turned toward upper-right
        du=18 if state=='think' else 0; far=0.74 if state=='think' else 0.80
        return [place(pill(32*s,62*s),(6+du)*s,0,24),place(pill(32*far*s,62*far*s),(48+du)*s,-2*s,24)]
    if opt=='B':  # hand-cut openings
        t=state=='think'; q=.72 if t else 1.0
        return [place(handcut(32*s,60*s,side=-1,squint=q),(2 if t else -2)*s,(-5 if t else 0)*s,6 if t else 20),place(handcut(30*s,57*s,side=1,squint=q),(44 if t else 40)*s,(-5 if t else 0)*s,42 if t else 28)]
    if opt=='C':  # optical lids
        lid=0.40 if state=='think' else 0.20; ang=-10 if state=='think' else -4
        return [screen_lid(place(pill(31*s,60*s,n=90),0,0,24),lid,ang),screen_lid(place(pill(28.5*s,56*s,n=90),41*s,-1*s,24),lid,ang)]
def seg_d(p,a,b):
    dx,dy=b[0]-a[0],b[1]-a[1]; L=dx*dx+dy*dy; t=max(0,min(1,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/L)); return math.hypot(p[0]-a[0]-t*dx,p[1]-a[1]-t*dy)
def wall(E,B):
    m=[b for b in B if b['n']=='mid'][0]; return [round(min(m['t']/2-seg_d(p,m['p0'],m['p1']) for p in e),2) for e in E]
def bbox(B):
    xs=[];ys=[]
    for b in B:
        for p in (b['p0'],b['p1']): xs+=[p[0]-b['t']/2,p[0]+b['t']/2]; ys+=[p[1]-b['t']/2,p[1]+b['t']/2]
    return min(xs),min(ys),max(xs),max(ys)
def fitf(B,N,frac):
    x0,y0,x1,y1=bbox(B); f=frac*N/max(x1-x0,y1-y0); return f,N/2-f*(x0+x1)/2,N/2-f*(y0+y1)/2
def shade(h,f):
    c=[int(h[i:i+2],16) for i in (1,3,5)]; return '#%02x%02x%02x'%tuple(max(0,min(255,round(v*f))) for v in c)
def render(svg,N): return Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(),output_width=N,output_height=N))).convert('RGBA')
# ---------- vector master (tile or bare) ----------
def master(opt,state='listen',N=1024,tile=True,frac=.80,socket=True,shadow=True,square=False):
    B=bands(); E=eyes(opt,state); f,ox,oy=fitf(B,N,frac if tile else .94); T=lambda p:(ox+f*p[0],oy+f*p[1])
    P=[(f"M{T(b['p0'])[0]:.2f},{T(b['p0'])[1]:.2f} L{T(b['p1'])[0]:.2f},{T(b['p1'])[1]:.2f}",b['t']*f) for b in B]
    D=["M"+" L".join(f"{T(p)[0]:.2f},{T(p)[1]:.2f}" for p in e)+" Z" for e in E]
    k=N/1024
    o=[f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}" viewBox="0 0 {N} {N}"><defs>',
       f'<linearGradient id="body" gradientUnits="userSpaceOnUse" x1="{.25*N}" y1="{.15*N}" x2="{.76*N}" y2="{.86*N}"><stop offset="0" stop-color="{shade(INK,1.07)}"/><stop offset="1" stop-color="{shade(INK,.95)}"/></linearGradient>',
       '<clipPath id="ce">'+"".join(f'<path d="{d}"/>' for d in D)+'</clipPath></defs>']
    if tile: o.append(f'<rect width="{N}" height="{N}" rx="{0 if square else .225*N}" fill="{BG}"/>')
    if shadow:
        for extra,op in ((22,.03),(12,.04),(4,.05)):
            o.append(f'<g transform="translate({6*k:.2f} {12*k:.2f})" opacity="{op}">'+"".join(f'<path d="{d}" stroke="#1c1830" stroke-linecap="round" stroke-width="{w+extra*k:.2f}"/>' for d,w in P)+'</g>')
    o+=[f'<path d="{d}" stroke="url(#body)" stroke-linecap="round" stroke-width="{w:.2f}"/>' for d,w in P]
    core=CORE if tile else APPBG
    o.append(f'<g clip-path="url(#ce)"><rect width="{N}" height="{N}" fill="{core}"/>')
    if socket:
        for i in range(1,11):
            dd=i*1.7*k
            o.append(f'<g transform="translate({dd*.5:.2f} {dd:.2f})">'+"".join(f'<path d="{d}" fill="none" stroke="#3a3358" stroke-opacity=".04" stroke-width="{2*dd:.2f}"/>' for d in D)+'</g>')
    o.append('</g></svg>'); return "".join(o),B,E
# ---------- direct small optical assets ----------
SMALL={64:dict(mid=14.0,out=9.0,gap=3.0),48:dict(mid=10.8,out=6.6,gap=2.5),24:dict(mid=5.9,out=3.2,gap=1.6),32:dict(mid=7.6,out=4.2,gap=2.0),16:dict(mid=4.6,out=2.1,gap=1.2)}
# pixel eye bitmaps per proposal/state at 32 and 16 (rows top->bottom, '#'=light core)
PIX={
 ('A','listen',24):[["##","##","##","##"],["#","#","#"]],
 ('A','think',24):[["#","#","#"],["#","#"]],
 ('B','listen',24):[["##","##","##",".#"],["##","##","##","#."]],
 ('B','think',24):[["##","#."],["##",".#"]],
 ('C','listen',24):[["##","##","##"],["##","##","##"]],
 ('C','think',24):[["##","##"],["##","##"]],
 ('A','listen',32):[["##","##","##","##","##"],["##","##","##","##"]],
 ('A','think',32):[["##","##","##","##"],["#","#","#"]],
 ('B','listen',32):[["###","###","###","##.",".#."],[".##","###","###",".##",".#."]],
 ('B','think',32):[["###","##."],[".##","###"]],
 ('C','listen',32):[["##","##","##","##"],["##","##","##","##"]],
 ('C','think',32):[["###","###"],["###","###"]],
 ('A','listen',16):[["##","##"],["#","#"]],
 ('A','think',16):[["#","#"],["#"]],
 ('B','listen',16):[["#","#"],["#","#"]],
 ('B','think',16):[["##"],["##"]],
 ('C','listen',16):[["#","#"],["#","#"]],
 ('C','think',16):[["##"],["##"]],
}
def small(opt,state,N,tile=True,square=False):
    sp=SMALL[N]; th=dict(TH); pitch=PITCH; rad=RAD
    for _ in range(5):
        B=bands(th,pitch,rad); f=fitf(B,N,.80 if tile else .94)[0]
        th={'top':sp['out']/f,'mid':sp['mid']/f,'bot':sp['out']/f}; pitch=(sp['mid']/2+sp['gap']+sp['out']/2)/f; rad=RAD*pitch/PITCH
    B=bands(th,pitch,rad); f,ox,oy=fitf(B,N,.80 if tile else .94); T=lambda p:(ox+f*p[0],oy+f*p[1])
    sc=pitch/PITCH; E=eyes(opt,state,sc)
    s=[f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}" viewBox="0 0 {N} {N}">']
    if tile: s.append(f'<rect width="{N}" height="{N}" rx="{0 if square else .225*N}" fill="{BG}"/>')
    s+=[f'<path d="M{T(b["p0"])[0]:.3f},{T(b["p0"])[1]:.3f} L{T(b["p1"])[0]:.3f},{T(b["p1"])[1]:.3f}" stroke="{INK}" stroke-linecap="round" stroke-width="{b["t"]*f:.3f}"/>' for b in B]
    m=[b for b in B if b['n']=='mid'][0]; a,b_=T(m['p0']),T(m['p1']); wm=m['t']*f/2
    core=CORE if tile else APPBG; walls=[]
    if N>=48:
        D=["M"+" L".join(f"{T(p)[0]:.3f},{T(p)[1]:.3f}" for p in e)+" Z" for e in E]
        s.append('<defs><clipPath id="ce">'+"".join(f'<path d="{d}"/>' for d in D)+'</clipPath></defs>')
        s.append(f'<g clip-path="url(#ce)"><rect width="{N}" height="{N}" fill="{core}"/><g transform="translate(.6 1.1)">'+"".join(f'<path d="{d}" fill="none" stroke="#3a3358" stroke-opacity=".24" stroke-width="2"/>' for d in D)+'</g></g>')
        walls=[round(min(wm-seg_d(T(p),a,b_) for p in e),2) for e in E]
    else:
        cents=[T((sum(p[0] for p in e)/len(e),sum(p[1] for p in e)/len(e))) for e in E]
        placed=[]
        for (cx,cy),bm in zip(cents,PIX[(opt,state,N)]):
            hgt=len(bm); wid=len(bm[0]); best=None
            for dx in (-1,0,1):
                for dy in (-1,0,1):
                    x0=round(cx-wid/2)+dx; y0=round(cy-hgt/2)+dy
                    cells=[(x0+i,y0+j) for j,row in enumerate(bm) for i,ch in enumerate(row) if ch=='#']
                    wl=min(wm-seg_d(q,a,b_) for (x,y) in cells for q in ((x,y),(x+1,y),(x,y+1),(x+1,y+1)))
                    sep=all(min(abs(x-px)+abs(y-py) for (px,py) in pc)>=2 for pc in placed for (x,y) in cells) if placed else True
                    score=(sep,min(wl,.8),-math.hypot(x0+wid/2-cx,y0+hgt/2-cy))
                    if best is None or score>best[0]: best=(score,cells,wl)
            _,cells,wl=best; placed.append(cells); walls.append(round(wl,2))
            s+= [f'<rect x="{x}" y="{y}" width="1" height="1" fill="{core}" shape-rendering="crispEdges"/>' for x,y in cells]
    s.append('</svg>'); return "".join(s),walls

# ---------- transparent mark: slices as filled outlines, eyes as true holes (even-odd) ----------
def stadium(p0,p1,r,n=40):
    dx,dy=p1[0]-p0[0],p1[1]-p0[1]; a=math.atan2(dy,dx); pts=[]
    for i in range(n+1):
        t=a+math.pi/2+math.pi*i/n; pts.append((p1[0]+r*math.cos(t+math.pi),p1[1]+r*math.sin(t+math.pi)))
    for i in range(n+1):
        t=a-math.pi/2+math.pi*i/n; pts.append((p0[0]+r*math.cos(t+math.pi),p0[1]+r*math.sin(t+math.pi)))
    return pts
def _d(pts): return "M"+" L".join(f"{x:.3f},{y:.3f}" for x,y in pts)+" Z"
def mark(opt,state,N,color=INK,frac=.94):
    """Transparent mark. N>=128: master geometry + vector eyes. N<=64: optical small geometry (+pixel eyes at <=32)."""
    if N>=128:
        B=bands(); E=eyes(opt,state); f,ox,oy=fitf(B,N,frac); T=lambda p:(ox+f*p[0],oy+f*p[1])
        holes=[_d([T(p) for p in e]) for e in E]; walls=wall(E,B)
    else:
        sp=SMALL[N]; th=dict(TH); pitch=PITCH; rad=RAD
        for _ in range(5):
            B=bands(th,pitch,rad); f=fitf(B,N,frac)[0]
            th={'top':sp['out']/f,'mid':sp['mid']/f,'bot':sp['out']/f}; pitch=(sp['mid']/2+sp['gap']+sp['out']/2)/f; rad=RAD*pitch/PITCH
        B=bands(th,pitch,rad); f,ox,oy=fitf(B,N,frac); T=lambda p:(ox+f*p[0],oy+f*p[1])
        if N>=48:
            E=eyes(opt,state,pitch/PITCH); holes=[_d([T(p) for p in e]) for e in E]
            m=[b for b in B if b['n']=='mid'][0]; a,b_=T(m['p0']),T(m['p1']); wm=m['t']*f/2
            walls=[round(min(wm-seg_d(T(p),a,b_) for p in e),2) for e in E]
        else:
            # reuse the pixel placement of the optical tile asset (same geometry when frac matches)
            svg,walls=small(opt,state,N,tile=False)
            import re
            cells=re.findall(r'<rect x="(-?\d+)" y="(-?\d+)" width="1" height="1"',svg)
            holes=[f"M{x},{y} h1 v1 h-1 Z" for x,y in cells]
    out=[f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}" viewBox="0 0 {N} {N}">']
    for b in B:
        body=_d(stadium(T(b['p0']),T(b['p1']),b['t']*f/2))
        if b['n']=='mid': out.append(f'<path fill="{color}" fill-rule="evenodd" d="{body} {" ".join(holes)}"/>')
        else: out.append(f'<path fill="{color}" d="{body}"/>')
    out.append('</svg>'); return "".join(out),walls
def resample(poly,n=64):
    # closed polygon -> n points, equal arc length, starting at the top-most point, clockwise (for morphing)
    L=[0]
    for i in range(len(poly)): L.append(L[-1]+math.dist(poly[i],poly[(i+1)%len(poly)]))
    tot=L[-1]; out=[]; j=0
    for k in range(n):
        t=tot*k/n
        while L[j+1]<t: j+=1
        P,Q=poly[j],poly[(j+1)%len(poly)]; u=(t-L[j])/max(1e-9,L[j+1]-L[j]); out.append((P[0]+u*(Q[0]-P[0]),P[1]+u*(Q[1]-P[1])))
    area=sum(out[i][0]*out[(i+1)%n][1]-out[(i+1)%n][0]*out[i][1] for i in range(n))
    if area<0: out=out[::-1]
    top=min(range(n),key=lambda i:out[i][1]); return out[top:]+out[:top]
