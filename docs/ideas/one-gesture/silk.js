/* Nova's silk on a way of one's own. The light, the paints and the hairs are those of window/src/ribbon/ribbon.wgsl; only the way is
   given by points, so that every strand can begin at a name. `day` is the same silk on a light page: its far end is the page.
   Silk.paint(canvas, { wide, high, dpr, fine, base, day, way: [[x, y, half width, turn, folds], ...], n, starts, gathers: [from, to] }) */
const Silk = (() => {
  const VERT = `#version 300 es
in vec3 P; in vec3 N; in vec3 T; in vec3 U; uniform vec2 size; out vec3 vN, vT, vU;
void main(){ vN=N; vT=T; vU=U; gl_Position=vec4(P.x/size.x*2.-1., 1.-P.y/size.y*2., -P.z/4000., 1.); }`
  const FRAG = `#version 300 es
precision highp float; in vec3 vN, vT, vU; out vec4 o;
uniform vec3 base, paints[4], body[16], second[16]; uniform float n, day, starts[16], row, seed, soft, born; uniform vec2 gathers, ends;
float h2(vec2 p){ p=fract(p*vec2(.1031,.1030)); p+=dot(p,p.yx+33.33); return fract((p.x+p.y)*p.x*13.7+p.y*7.3); }
float n2(vec2 p){ vec2 i=floor(p),f=p-i; f=f*f*(3.-2.*f); i+=seed*17.; return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y); }
vec3 lin(vec3 c){ return pow(c,vec3(2.2)); }
vec3 paintAt(float u){ u=clamp(u,0.,1.)*3.; vec3 a=mix(lin(paints[0]),lin(paints[1]),smoothstep(0.,1.,u)), b=mix(a,lin(paints[2]),smoothstep(1.,2.1,u)); return mix(b,lin(paints[3]),smoothstep(2.25,3.1,u)); }
void main(){
  float u=vU.x, l=vU.y/260., x=vU.z, s=u*2.-1., per=fwidth(u)*2.;
  vec3 N=normalize(vN); float back=smoothstep(.34,-.34,N.z); if(N.z<0.) N=-N; N=normalize(N+vec3(0.,0.,.06));
  vec3 L=normalize(vec3(-.45,.75,.62)), H=normalize(L+vec3(0,0,1));
  float dif=pow(clamp(dot(N,L)*.62+.38,0.,1.),1.7), th=dot(normalize(vT),H), an=pow(sqrt(max(0.,1.-th*th)),18.)*pow(clamp(dot(N,H),0.,1.),14.), rim=pow(1.-clamp(N.z,0.,1.),3.2)*clamp(dot(N,L)*.8+.45,0.,1.), sheen=an*.9+rim;
  float fi=0., f=26., a=.5; for(int i=0;i<4;i++){ fi+=(n2(vec2(s*f+float(i)*9.1,l*(1.1+float(i)*.55)))-.5)*a*smoothstep(.9,.25,f*per); f*=2.35; a*=.82; }
  // how far they have come together here, each strand in its own turn
  float at=u*n, id=clamp(floor(at),0.,n-1.), turn=fract(id*.61803+.37), g0=smoothstep(gathers.x,gathers.y,vU.y), g=clamp(g0*1.35-turn*.35,0.,1.);
  float d=abs(fract(at)-.5)*2., e=fwidth(at)*1.6, hair=.24*(n2(vec2(u*n*7.,l*2.4))-.5)*(1.-g), wide=mix(row,1.02,pow(g,1.7)); wide=max(wide,e*.55);
  float is=g>=.995?1.:1.-smoothstep(wide-e*.5,wide+e*.5,d+hair*smoothstep(.1,.5,g));
  is*=smoothstep(starts[int(id)],starts[int(id)]+born,x);
  vec3 one=mix(lin(body[int(id)]),lin(second[int(id)]),.35+.3*fi), warm=paintAt(u*.92+.17*sin(l*1.5)+fi*.05+back*.14), c, glow=lin(paints[3]);
  float edge=smoothstep(0.,1.,smoothstep(0.,mix(.004,soft,g0),u+(n2(vec2(s*9.,l*.8))-.5)*.47*soft*g0+fi*.05*g0))*smoothstep(0.,.012+per,1.-u);
  float ends1=1.-smoothstep(ends.x,ends.y,vU.y+80.*(n2(vec2(s*6.,3.))-.5)); float al=is*edge*ends1, mixed=smoothstep(.3,.95,g);
  if(day<.5){
    vec3 dim=mix(lin(paints[0])*1.25,lin(paints[1]),.45), 
    // in half light blue goes first and red last, so cream turns to ember and never to grey
    sh=pow(vec3(1.36*max(0.,dif-.045)),vec3(.84,1.14,1.72)), up=pow(vec3(sheen),vec3(.86,1.14,1.6)), q=mix(dim,warm,smoothstep(.10,.62,dif))*sh*(1.+fi*.5)+mix(warm,glow,.62)*up*(1.+fi*1.2);
    vec3 its=one*mix(.75,(.16+1.05*dif),g)*(1.+fi*.5)+lin(second[int(id)])*sheen*.35*g; c=mix(its,q,mixed); c/=1.+max(vec3(0.),c-.82)*.9; c=lin(base)*(1.-clamp(c*1.1,0.,1.))+c;
  } else {
    // on a light page the cloth keeps its paint and only the folds get deeper; what shines turns to the page
    float deep=1.-dif; vec3 q=warm*(1.+fi*.34); q=mix(q,q*vec3(1.,.70,.52),deep*.72); q=mix(q,lin(base),clamp(sheen*.72+smoothstep(.62,1.,dif)*.26,0.,.9)*(1.+fi*.7));
    vec3 its=one*mix(1.,.72+.42*dif,g)*(1.+fi*.3); c=mix(its,q,mixed);
  }
  vec3 v=pow(clamp(c,0.,1.),vec3(1./2.2)); if(al<.004) discard; o=vec4(v,al);
  float gr=h2(gl_FragCoord.xy)+h2(gl_FragCoord.xy*1.31+7.)-1.; o.rgb+=gr*.018; }`
  const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255)
  const cat = (p, t) => { const n = p.length - 1, x = Math.max(0, Math.min(.99999, t)) * n, i = Math.floor(x), f = x - i, a = p[Math.max(0, i - 1)], b = p[i], c = p[i + 1], d = p[Math.min(n, i + 2)]; return .5 * (2 * b + (c - a) * f + (2 * a - 5 * b + 4 * c - d) * f * f + (3 * b - a - 3 * c + d) * f * f * f) }
  const paint = (canvas, o) => {
    const W = Math.round(o.wide * o.dpr), H = Math.round(o.high * o.dpr), ss = o.fine || 2, room = document.createElement('canvas'); room.width = W * ss; room.height = H * ss
    const gl = room.getContext('webgl2', { antialias: true, alpha: true, premultipliedAlpha: false, preserveDrawingBuffer: true }), prog = gl.createProgram()
    for (const [k, src] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]]) { const s = gl.createShader(k); gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(s)); gl.attachShader(prog, s) }
    gl.linkProgram(prog); if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(prog)); gl.useProgram(prog)
    const M = 2000, r = Math.round(M * (o.even ?? .035)), even = p => { let a = Array.from({ length: M + 1 }, (_, i) => cat(p, i / M)); for (let k = 0; k < 3; k++) { const q = i => i < 0 ? 2 * a[0] - a[Math.min(M, -i)] : i > M ? 2 * a[M] - a[Math.max(0, 2 * M - i)] : a[i]; let sum = 0; const out = []; for (let i = -r; i <= r; i++) sum += q(i); for (let i = 0; i <= M; i++) { out.push(sum / (2 * r + 1)); sum += q(i + r + 1) - q(i - r) } a = out } return a }
    const val = (a, t) => { const x = Math.max(0, Math.min(1, t)) * M, i = Math.min(M - 1, Math.floor(x)); return a[i] + (a[i + 1] - a[i]) * (x - i) }
    const NT = o.along || 520, NU = o.n * 18, ch = k => even(o.way.map(p => p[k] ?? 0)), [X, Y, B, R, F] = [0, 1, 2, 3, 4].map(ch), at = (u, t) => {
      const e = .002, x = val(X, t), y = val(Y, t), dx = val(X, t + e) - val(X, t - e), dy = val(Y, t + e) - val(Y, t - e), m = Math.hypot(dx, dy) || 1, nx = -dy / m, ny = dx / m, w = val(B, t), th = val(R, t), k = val(F, t), s = u * 2 - 1
      const h = k * (.5 * (s * s - .33) + .16 * Math.sin(4 * s + 1.2 + t * 5)), a = Math.cos(th), b = Math.sin(th), across = w * (s * a - h * b), deep = w * (s * b + h * a); return [x + nx * across, y + ny * across, deep] }
    const row = (NU + 1), P = new Float32Array((NT + 1) * row * 12); const pos = []; let len = 0, last
    for (let i = 0; i <= NT; i++) { const t = i / NT, line = []; for (let j = 0; j <= NU; j++) line.push(at(j / NU, t)); const c = [val(X, t), val(Y, t)]; if (last) len += Math.hypot(c[0] - last[0], c[1] - last[1]); last = c; pos.push([line, len]) }
    for (let i = 0; i <= NT; i++) for (let j = 0; j <= NU; j++) { const p = pos[i][0][j], a = pos[Math.max(0, i - 1)][0][j], b = pos[Math.min(NT, i + 1)][0][j], c = pos[i][0][Math.max(0, j - 1)], d = pos[i][0][Math.min(NU, j + 1)], t = [b[0] - a[0], -(b[1] - a[1]), b[2] - a[2]], s = [d[0] - c[0], -(d[1] - c[1]), d[2] - c[2]]
      const N = [s[1] * t[2] - s[2] * t[1], s[2] * t[0] - s[0] * t[2], s[0] * t[1] - s[1] * t[0]]; P.set([p[0], p[1], p[2], ...N.map(v => v * (o.flip ? -1 : 1)), ...t, j / NU, pos[i][1], p[0]], (i * row + j) * 12) }
    const idx = new Uint32Array(NT * NU * 6); let q = 0; for (let i = 0; i < NT; i++) for (let j = 0; j < NU; j++) { const a = i * row + j; idx.set([a, a + 1, a + row, a + 1, a + row + 1, a + row], q); q += 6 }
    gl.bindVertexArray(gl.createVertexArray()); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, P, gl.STATIC_DRAW); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, idx, gl.STATIC_DRAW)
    ;['P', 'N', 'T', 'U'].forEach((k, i) => { const l = gl.getAttribLocation(prog, k); if (l >= 0) { gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, 3, gl.FLOAT, false, 48, i * 12) } })
    const un = k => gl.getUniformLocation(prog, k), pad = a => [...a, ...Array(16)].slice(0, 16).map(v => v ?? 0)
    gl.uniform2f(un('size'), o.wide, o.high); gl.uniform3fv(un('base'), rgb(o.base)); gl.uniform3fv(un('paints'), o.paints.flatMap(rgb)); gl.uniform3fv(un('body'), [...Array(16)].flatMap((_, i) => rgb(o.kinds[i % o.kinds.length][0]))); gl.uniform3fv(un('second'), [...Array(16)].flatMap((_, i) => rgb(o.kinds[i % o.kinds.length][1])))
    gl.uniform1f(un('n'), o.n); gl.uniform1f(un('day'), o.day ? 1 : 0); gl.uniform1fv(un('starts'), pad(o.starts)); gl.uniform1f(un('row'), o.thin || .07); gl.uniform1f(un('seed'), o.seed ?? 5); gl.uniform1f(un('soft'), o.soft ?? .34); gl.uniform1f(un('born'), o.born ?? 14); gl.uniform2fv(un('gathers'), o.gathers); gl.uniform2fv(un('ends'), o.ends || [1e6, 2e6])
    gl.viewport(0, 0, room.width, room.height); const b = rgb(o.base); gl.clearColor(b[0], b[1], b[2], 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); gl.enable(gl.DEPTH_TEST); gl.depthFunc(gl.LEQUAL); gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    gl.drawElements(gl.TRIANGLES, idx.length, gl.UNSIGNED_INT, 0)
    canvas.width = W; canvas.height = H; const g = canvas.getContext('2d'); g.imageSmoothingQuality = 'high'; g.drawImage(room, 0, 0, W, H); return { rows: [...Array(o.n)].map((_, i) => at((i + .5) / o.n, 0)) }
  }
  return { paint }
})()
