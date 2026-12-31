/* The generator. One ribbon is one sheet: a bent strip that turns while it runs. For each dot the shader finds where the sheet
   passes over it, front and back, and lights it from the top left. No picture lies anywhere: a member is a row of numbers.
   Ribbon.paint(canvas, { member, base, wide, high, dpr }): the class of the member says which hand draws it. */
const Ribbon = (() => {
  const FRAG = `#version 300 es
precision highp float;
uniform vec4 R[14];                    // what each row is stands in ribbon.wgsl
#define size (floor(R[0].xy*R[0].z+.5))
#define dpr R[0].z
#define way R[0].w
#define A R[1]
#define seed R[1].w
#define B R[2]
#define aa R[2].w
#define C R[3]
#define D vec4(R[4].x,R[4].y,0.,R[4].z)
#define E vec4(R[4].w,R[5].x,R[5].y,0.)
#define GRAIN R[5].z
#define F R[6]
#define focus R[7].xy
#define calm R[8]
#define base R[9].xyz
#define c0 R[10].xyz
#define c1 R[11].xyz
#define c2 R[12].xyz
#define c3 R[13].xyz
out vec4 o;
const float PI = 3.14159265;
float h1(float n){ return fract(sin(n*127.1+seed*3.17)*43758.5453); }
float h2(vec2 p){ p=fract(p*vec2(.1031,.1030)); p+=dot(p,p.yx+33.33); return fract((p.x+p.y)*p.x*13.7+p.y*7.3); }
float n1(float x){ float i=floor(x),f=x-i; f=f*f*(3.-2.*f); return mix(h1(i),h1(i+1.),f); }
float n2(vec2 p){ vec2 i=floor(p),f=p-i; f=f*f*(3.-2.*f); i+=seed*17.;
  return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y); }
vec3 lin(vec3 c){ return pow(c,vec3(2.2)); }
vec3 paintAt(float u){ u=clamp(u,0.,1.)*3.;
  vec3 a=mix(lin(c0),lin(c1),smoothstep(0.,1.,u)), b=mix(a,lin(c2),smoothstep(1.,2.1,u)); return mix(b,lin(c3),smoothstep(2.25,3.1,u)); }

// A dot of the box, in the measure of the ribbon: x along it, y across. A.x direction, A.y how much its way bends.
vec2 frame(vec2 p){
  float c=cos(A.x), s=sin(A.x); p=mat2(c,s,-s,c)*p;
  float k=A.y; if(abs(k)<.02) return p;
  float R=1./k; vec2 q=p-vec2(0.,R); float r=length(q);
  float a=atan(q.x*sign(R),-q.y*sign(R));
  return vec2(a*abs(R),(abs(R)-r)*sign(R));
}
// The strip cut across at x: the height and the depth of its point s (-1 to 1).
vec2 cut(float s,float t){
  float th=B.x+B.y*t+B.z*sin(t*1.9), w=A.z;
  float h=C.x*(s*s-.33)+C.y*sin(C.z*s+C.w+D.x*t);
  float a=cos(th), b=sin(th);
  return w*vec2(s*a-h*b, s*b+h*a);
}
struct Hit { float s, z, dy; vec3 n; };

vec3 lightOf(Hit h, float t, vec3 tang, out float sheen, out float dif){
  vec3 n=h.n; vec3 L=normalize(vec3(-.45,.75,.62)), V=vec3(0,0,1), H=normalize(L+V);
  // the light comes from the top left of the box, whatever way the ribbon runs
  float ca=cos(A.x), sa=sin(A.x); L.xy=mat2(ca,sa,-sa,ca)*L.xy; H=normalize(L+V);
  dif=pow(clamp(dot(n,L)*.62+.38,0.,1.),1.7);
  float th=dot(tang,H); float an=pow(sqrt(max(0.,1.-th*th)),18.)*pow(clamp(dot(n,H),0.,1.),14.);
  float rim=pow(1.-clamp(n.z,0.,1.),3.2)*clamp(dot(n,L)*.8+.45,0.,1.);
  sheen=an*.9+rim; return n;
}
float fine(float s,float t,float per){            // hairs along it: they go before they are finer than a dot
  float v=0., f=26., a=.5;
  for(int i=0;i<4;i++){ float k=smoothstep(.9,.25,f*per); v+=(n2(vec2(s*f+float(i)*9.1,t*(1.1+float(i)*.55)))-.5)*a*k; f*=2.35; a*=.82; }
  return v;
}

// A pull of a hand: hairs begin unevenly, and near the end one after the other has no more paint. F: from, to, where it gets dry.
float pull(float s,float t,float per){
  float r=(t-F.x)/(F.y-F.x); if(r<-.05||r>1.12) return 0.;
  float k1=smoothstep(1.,.3,30.*per), k2=smoothstep(1.,.3,84.*per);
  float tuft=n2(vec2(s*6.+9.,t*.35)), hair=mix(.5,n2(vec2(s*30.+3.,t*.8)),k1), thin=mix(.5,n2(vec2(s*84.+5.,t*1.5)),k2);
  float begins=smoothstep(-.01,.07,r-.10*tuft-.07*hair-.035*thin-.03*s*s);
  float left=1.-smoothstep(F.z,1.02,r+.10*(tuft-.5)), soft=.16;
  float gap=smoothstep(-soft,soft,left*.92-(tuft*.42+hair*.36+thin*.22)*.86+smoothstep(.6,1.,left)*.9);
  return begins*gap*(1.-smoothstep(.98,1.08,r));
}
// The same for one line of many: each has a beginning and an end of its own.
float pullLine(float id,float t){
  float r=(t-F.x)/(F.y-F.x), a=.16*h1(id+11.), b=mix(F.z,1.04,pow(h1(id+23.),.7));
  return smoothstep(a,a+.07,r)*(1.-smoothstep(b-.16,b,r));
}

vec4 sheet(vec2 q, float px){
  float t=q.x, y=q.y, e=.012;
  const int N=44; Hit hs[5]; int c=0;
  float s0=-1.; float f0=cut(s0,t).x-y;
  for(int i=1;i<=N;i++){ float s1=-1.+2.*float(i)/float(N); float f1=cut(s1,t).x-y;
    if(f0*f1<=0. && c<5){ float a=s0,b=s1,fa=f0,fb=f1; 
      for(int k=0;k<3;k++){ float m=clamp((a*fb-b*fa)/(fb-fa+1e-9*sign(fb-fa+1e-12)),min(a,b),max(a,b)); float fm=cut(m,t).x-y; if(fa*fm<=0.){b=m;fb=fm;}else{a=m;fa=fm;} }
      float s=abs(fa)<abs(fb)?a:b;
      vec2 P=cut(s,t), S=(cut(s+e,t)-cut(s-e,t))/(2.*e), T=(cut(s,t+e)-cut(s,t-e))/(2.*e);
      vec3 n=normalize(vec3(T.x*S.y-T.y*S.x,-S.y,S.x)); 
      hs[c].s=s; hs[c].z=P.y; hs[c].dy=S.x; hs[c].n=n; c++; }
    s0=s1; f0=f1; }
  // the farthest first
  for(int i=0;i<c;i++) for(int j=i+1;j<c;j++) if(hs[j].z<hs[i].z){ Hit x=hs[i]; hs[i]=hs[j]; hs[j]=x; }
  vec3 col=vec3(0.); float al=0.; vec3 B0=lin(base);
  for(int i=0;i<c;i++){
    Hit h=hs[i]; float back=step(h.n.z,0.); if(back>.5) h.n=-h.n;
    float per=px/max(abs(h.dy),.02);
    vec2 T=(cut(h.s,t+e)-cut(h.s,t-e))/(2.*e); vec3 tang=normalize(vec3(1.,T));
    float sheen,dif; lightOf(h,t,tang,sheen,dif);
    float u=h.s*.5+.5; float fi=fine(h.s,t,per);
    float over=i<c-1?mix(.34,1.,smoothstep(0.,1.1*A.z,hs[i+1].z-h.z)):1.;
    if(way<.5){                                             // silk
      float ed=D.y; 
      float a1=smoothstep(0.,1.,smoothstep(0.,ed,u+(n2(vec2(h.s*9.,t*.8))-.5)*ed*.5+fi*ed*.16))*smoothstep(0.,.012+per,1.-u);
      vec3 p=paintAt(u*.92+.17*sin(t*1.5)+fi*.05+back*.14);
      vec3 dim=mix(lin(c0)*1.25,lin(c1),.45); vec3 q3=mix(dim,p,smoothstep(.10,.62,dif))*(.05+1.34*dif)*(1.+fi*D.w*2.2);
      q3+=mix(p,lin(c3),.62)*sheen*E.x*(1.+fi*1.2);
      q3=q3*over+B0*.35*(1.-dif);
      float a=a1*mix(.93,1.,dif)*pull(h.s,t,per);
      col=mix(col,q3,a); al=mix(al,1.,a);
    } else if(way<2.5){                                     // lines
      float many=E.y; float f=(h.s*.5+.5)*many; float d=abs(fract(f)-.5);
      float wpx=E.z*dpr; float dp=d/(many*.5)*max(abs(h.dy),1e-4)/px;   // dots from the middle of the line
      float id=floor(f); float line=1.-smoothstep(wpx*.5-.35,wpx*.5+.55,dp);
      float dens=min(1.,(wpx+.2)/(max(abs(h.dy),1e-4)/px*2./many));     // where they stand so close that they are one
      line=mix(line,dens,smoothstep(1.4,.7,max(abs(h.dy),1e-4)/px*2./many));
      vec3 p=paintAt(u+.12*sin(t*1.2)+.05*(h1(id)-.5));
      float deep=smoothstep(-A.z,A.z*.9,h.z);
      float ends=smoothstep(0.,.10,u)*smoothstep(0.,.10,1.-u);
      float g=(.10+.95*dif*dif+.6*sheen)*mix(.22,1.,deep)*(.72+.56*h1(id+3.))*mix(.5,1.,ends)*pullLine(id,t);
      vec3 q3=mix(mix(mix(lin(c0),lin(c1),.6),p,smoothstep(.08,.5,dif)),lin(c3),clamp(sheen*.5,0.,.7))*g*2.05*line; line*=pullLine(id,t);
      col=col*(1.-line*.55*deep)+q3; al=max(al,line);
    } else {                                                // light on black
      float a1=smoothstep(0.,.30,u)*smoothstep(0.,.02+per,1.-u)*pull(h.s,t,per);
      vec3 tone=mix(vec3(1.),lin(c3)*1.05,.10);
      vec3 q3=B0*(.72+.28*dif)+tone*(pow(dif,3.2)*.15+sheen*.62*E.x)*(1.+fi*D.w*1.5);
      col=mix(col,max(q3*mix(1.,over,.7),B0*.92),a1*.96); al=mix(al,1.,a1*.96);
    }
  }
  return vec4(col,al);
}

// A stroke of a wide brush. s across it, t along it from E.y to E.z. The paint is not mixed through, and it runs dry.
vec4 stroke(vec2 q, float px){
  float t=q.x, a=F.x, b=F.y, len=b-a, r=(t-a)/len, w=A.z;
  float s=(q.y+w*(.030*sin(t*1.7)+.012*sin(t*4.1+B.x)))/w;
  s/=mix(.86,1.,smoothstep(0.,.22,r))*mix(1.,.93,smoothstep(.55,1.,r));
  if(abs(s)>1.2||r<-.1||r>1.12) return vec4(0.);
  float per=px/w, k1=smoothstep(1.,.3,30.*per), k2=smoothstep(1.,.3,84.*per), k3=smoothstep(1.,.3,210.*per);
  // how much paint each hair still has: it goes along the stroke, unevenly, and comes quickly at its beginning
  float tuft=n2(vec2(s*7.+9.,t*.35)), hair=mix(.5,n2(vec2(s*30.+3.,t*.8)),k1), thin=mix(.5,n2(vec2(s*84.+5.,t*1.5)),k2), dust=mix(.5,n2(vec2(s*210.,t*4.)),k3);
  float mixed=tuft*.40+hair*.30+thin*.20+dust*.10;
  float left=1.-smoothstep(F.z,1.03,r+.05*(tuft-.5));          // 1 full, 0 dry
  float begins=smoothstep(-.012,.045,r-.05*s*s-.080*tuft-.075*hair-.035*thin);
  float soft=.10+.05*(1.-left);
  float gap=smoothstep(-soft,soft,left*.86+.02-mixed*.86+(left>.98?1.:0.)+smoothstep(.75,1.,left)*.5);
  float side=1.-smoothstep(.0,.045+per,abs(s)-.955+.05*(hair-.5)+.035*(thin-.5)-.03*tuft+.10*(1.-left));
  float al=begins*gap*side*(1.-smoothstep(1.0,1.07,r));
  // the paint is not mixed through: wide streaks, and thin ones that a few hairs carry
  float u=.46+.40*s+.50*(n2(vec2(s*2.6+31.,t*.55))-.5)+.24*(tuft-.5)+.20*(hair-.5)+.08*(thin-.5)+.10*sin(t*1.3);
  vec3 p=paintAt(u);
  float e=.004;
  #define HGT(x) (.0120*n2(vec2((x)*30.+3.,t*.8))*k1+.0060*n2(vec2((x)*84.+5.,t*1.5))*k2+.0016*n2(vec2((x)*210.,t*4.))*k3+.060*n2(vec2((x)*4.+7.,t*.5))+.040*smoothstep(.80,.94,abs(x))*smoothstep(1.02,.94,abs(x))+.20*(1.-(x)*(x)))
  float g=(HGT(s+e)-HGT(s-e))/(2.*e);
  float ca=cos(A.x), sa=sin(A.x); vec2 L=mat2(ca,sa,-sa,ca)*vec2(-.45,.75);
  float ph=A.y*t; L=mat2(cos(ph),-sin(ph),sin(ph),cos(ph))*L;
  float bow=.55*cos(r*3.4-.5);                                     // the hand turns: the light runs along the stroke
  vec3 n=normalize(vec3(-bow*.5,-g*1.25,1.)), LL=normalize(vec3(L,.62)), H=normalize(LL+vec3(0.,0.,1.));
  float dif=pow(clamp(dot(n,LL)*.75+.25,0.,1.),1.6), sp=pow(clamp(dot(n,H),0.,1.),22.);
  float fall=mix(1.18,.55,smoothstep(0.,1.05,r));
  vec3 dim=mix(lin(c0)*1.2,lin(c1),.5); vec3 col=mix(dim,p,smoothstep(.05,.5,dif))*(.07+1.30*dif)*fall+mix(p,lin(c3),.55)*sp*.40*E.x*fall;
  return vec4(col,al);
}

void main(){
  vec2 px0=vec2(gl_FragCoord.x,size.y-gl_FragCoord.y); vec2 css=size/dpr;
  float asp=css.x/css.y; float hh=css.y*.5, ww=hh*pow(asp,.72);
  float zoom=mix(.74,1.,smoothstep(28.,120.,min(css.x,css.y)));  // close to: one fold is enough for a small one
  vec3 sum=vec3(0.); float sa=0.; int n=int(aa);
  vec3 B0=lin(base);
  for(int i=0;i<n;i++)for(int j=0;j<n;j++){
    vec2 p=(px0-.5+(vec2(i,j)+.5)/float(n));
    vec2 q=vec2((p.x/size.x-.5)*2.*pow(asp,.72), -(p.y/size.y-.5)*2.); q*=zoom; q-=vec2(focus.x*pow(asp,.72),focus.y)*mix(.35,1.,smoothstep(28.,120.,min(css.x,css.y)));
    q=frame(q); float px=2.*zoom/size.y;
    vec4 c=(way>.5&&way<1.5)?stroke(q,px):sheet(q,px);
    // lines carry their own light, the others cover what is under them
    vec3 v=(way>1.5&&way<2.5)?B0*(1.-.35*c.a)+c.rgb:((way>.5&&way<1.5)?mix(B0,c.rgb,c.a):B0*(1.-c.a)+c.rgb);
    sum+=v/(1.+max(vec3(0.),v-.82)*.9);
  }
  vec3 v=sum/float(n*n);
  // where words stand it sinks into the ground
  vec2 f=vec2(px0.x/size.x,px0.y/size.y);
  if(calm.z<1.){ float m=smoothstep(calm.x,calm.y,f.y); if(calm.w>.5) m=1.-smoothstep(calm.x,calm.y,f.x); float left=pow(1.-m*(1.-pow(calm.z,1./2.2)),2.2); v=mix(B0,v,left); }
  v=pow(clamp(v,0.,1.),vec3(1./2.2));
  float lum=dot(v,vec3(.3,.6,.1)); float g=h2(px0+seed*31.)+h2(px0*1.31+7.)-1.;
  v+=g*GRAIN*(.35+smoothstep(.02,.5,lum))*mix(.45,1.,smoothstep(40.,200.,min(css.x,css.y)));
  o=vec4(v,1.);
}`
  const VERT = '#version 300 es\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}'
  let gl, prog, at, room
  const start = () => {
    room = document.createElement('canvas'); gl = room.getContext('webgl2', { antialias: false, preserveDrawingBuffer: true, alpha: false })
    if (!gl) throw Error('This needs WebGL 2')
    prog = gl.createProgram()
    for (const [kind, src] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, GATHERS(FRAG)]]) { const s = gl.createShader(kind); gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(s)); gl.attachShader(prog, s) }
    gl.linkProgram(prog); if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(prog))
    gl.useProgram(prog); gl.bindVertexArray(gl.createVertexArray()); const all = {}; at = n => all[n] ??= gl.getUniformLocation(prog, n)
  }
  const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255), rad = d => d * Math.PI / 180
  /* The 14 rows of numbers that both programs read: this one and ribbon.wgsl. What each one is stands there. */
  const HANDS = { silk: 0, stroke: 1, lines: 2, light: 3 }
  const record = (m, way, ask, dpr) => {
    const least = Math.min(ask.wide, ask.high), wide = (ask.wide / ask.high) ** .72
    // In a wide box the end on the left goes on. With a bow below 0 the pull runs from right to left.
    const longer = 1 + m.long * Math.max(0, wide / 1.34 - 1), from = m.bow < 0 ? m.from : m.from * longer, to = m.bow < 0 ? m.to * longer : m.to
    return [[ask.wide, ask.high, dpr, HANDS[way]], [rad(m.turn), m.bow, m.width, m.seed], [rad(m.lie), m.twist, m.sway, ask.aa || 3], [m.bend, m.fold, m.bands, m.phase],
      [m.roll, m.feather, m.hairs, m.light], [Math.round(Math.max(9, Math.min(m.many, least * .5))), Math.max(.55, Math.min(.9, least / 180)), m.grain * (way === 'light' ? .8 : 1), 0],
      [from, to, m.dry, 0], [m.at[0], -m.at[1], 0, 0], ask.calm || [0, 1, 1, 0], ...[ask.base, ...m.paints].map(c => [...rgb(c), 0])]
  }
  const numbers = ask => {
    const m = { ...MEMBERS[ask.member], ...(ask.change || {}) }, way = ask.way || CLASSES[m.of].hand, dpr = ask.dpr || devicePixelRatio || 1
    // One of many of a kind has the paints of its kind and a way of its own, from its name.
    if (ask.own) { let h = 2166136261; for (const c of ask.own) h = Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0; const r = i => ((Math.imul(h ^ (i * 2654435761), 1597334677) >>> 0) / 4294967296 - .5) * 2; m.seed += r(1) * 9; m.lie += r(2) * 70; m.turn += r(3) * 26; m.bow += r(4) * .22; m.phase += r(5) * 2.5; m.twist *= 1 + r(6) * .25 }
    // Under the pointer a sheet turns. A stroke has no other side to show: the hand pulls it a little further.
    const turned = ask.turned || 0
    if (way === 'stroke') { m.to += turned * .3; m.dry += turned * .08; m.turn += turned * 3 } else { m.lie += turned * 11; m.phase += turned * .22 }
    // a long one leaves its beginning to the words
    if (ask.wide > ask.high * 2.6) m.at = [m.at[0] + .22, m.at[1]]
    return record(m, way, ask, dpr)
  }
  const paint = (canvas, ask) => {
    if (!gl) start()
    const dpr = ask.dpr || devicePixelRatio || 1
    const r = numbers(ask), W = Math.round(ask.wide * dpr), H = Math.round(ask.high * dpr)
    if (room.width < W || room.height < H) { room.width = Math.max(room.width, W); room.height = Math.max(room.height, H) }
    gl.viewport(0, 0, W, H); gl.uniform4fv(at('R'), new Float32Array(r.flat())); gl.uniform4fv(at('G'), new Float32Array(ask.gathers || [0, 0, 0, 0]))
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    canvas.width = W; canvas.height = H; canvas.getContext('2d').drawImage(room, 0, room.height - H, W, H, 0, 0, W, H)
  }
  // Where words stand on a card it sinks into the ground: words begin `from` dots above the lower edge.
  const sinks = (high, from = 52) => [Math.max(0, .5 - from / high), 1 - from / high, .02, 0]
  // Beside a head's words, which stand on the left.
  const beside = [.2, .62, .02, 1]
  return { paint, sinks, beside, record: numbers, FRAG }
})()
