/**
 * The book's sky, moving. This is `backgrounds/blend.js` written for the graphics card: the same
 * diagonal blend pulled into one slow swirl, the same silky streaks along the flow, the same stops
 * (`sky.gen.ts`). On top of it the page can stand ridges: hills cut from the same blend, far ones in
 * haze and near ones in peach, each lit along its crest.
 */
export const STOPS = 12;
export const RIDGES = 6;

export const VERT = 'attribute vec2 p; void main(){ gl_Position = vec4(p, 0., 1.); }';

export const FRAG = `
precision highp float;
uniform vec2 uRes;
uniform float uTime;
uniform float uLayers;          /* 1 sky, 2 ridges on nothing, 3 both */
uniform vec3 uCol[${STOPS}];
uniform float uPos[${STOPS}];
uniform float uAngle, uSwirl, uSig, uWarp, uStreak, uFine, uT0, uSpan, uShift;
uniform vec2 uCenter;
uniform float uCount, uTop, uBottom, uScale, uSeed, uLift;
uniform vec4 uTone;             /* crest tone far, crest tone near, run far, run near */
uniform vec3 uRim;
uniform float uRimK, uRimW;
uniform vec3 uGround;
uniform float uGroundOn;

float hash(vec2 p){ vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float vnoise(vec2 p){
  vec2 i = floor(p), f = fract(p), u = f*f*f*(f*(f*6. - 15.) + 10.);
  return mix(mix(hash(i), hash(i + vec2(1., 0.)), u.x), mix(hash(i + vec2(0., 1.)), hash(i + vec2(1., 1.)), u.x), u.y);
}
float fbm(vec2 p){ float s = 0., a = .5, t = 0.; for (int i = 0; i < 4; i++){ s += a*vnoise(p); t += a; p = p*2.03 + vec2(17.1, 9.7); a *= .5; } return s/t; }
float fbm2(vec2 p){ float s = 0., a = .5, t = 0.; for (int i = 0; i < 2; i++){ s += a*vnoise(p); t += a; p = p*2.03 + vec2(17.1, 9.7); a *= .5; } return s/t; }
vec3 ramp(float t){
  t = clamp(t, 0., 1.);
  vec3 c = uCol[0];
  for (int i = 1; i < ${STOPS}; i++) c = mix(c, uCol[i], smoothstep(uPos[i-1], uPos[i], t));
  return c;
}

/* One hill line: two long swells and a wander. */
float ridge(float x, float fi, float sp){
  return .105 * sin(x*3.9 + uTime*sp*3. + fi*1.3) * (.6 + .4*sin(x*.9 + fi*2.))
       + .034 * sin(x*8.6 - uTime*sp*2. + fi*4.1)
       + .11 * (fbm(vec2(x*1.5 + uTime*sp, fi*9.1 + uSeed)) - .5);
}

vec3 sky(vec2 frag){
  vec2 p = vec2(frag.x, uRes.y - frag.y) / uRes.y;
  float asp = uRes.x / uRes.y, drift = uTime * .012;
  vec2 c = vec2(uCenter.x * asp, uCenter.y), d = p - c;
  float th = uSwirl * exp(-dot(d, d) / (uSig * uSig)) + sin(drift * 1.7) * .08;
  float ct = cos(th), st = sin(th);
  p = c + vec2(d.x*ct - d.y*st, d.x*st + d.y*ct);
  float ca = cos(uAngle), sa = sin(uAngle);
  float along = p.x*ca - p.y*sa, across = p.x*sa + p.y*ca;
  float w1 = fbm(vec2(along*.55 + 3. + drift, across*1.5 + 1.)) - .5;
  float w2 = fbm(vec2(along*.5 + 9., across*1.3 + 4. - drift*.7)) - .5;
  float a2 = along + w1*.9, c2 = across + w2*uWarp*1.6;
  float t = (c2 - uT0) / uSpan + (fbm(vec2(a2*.7 + drift*.6, c2*3.2)) - .5) * uWarp;
  t += (fbm(vec2(a2*.9 + 5., c2*26.)) - .5) * uStreak * .7;
  float fine = (fbm2(vec2(a2*1.4, c2*150.)) - .5) * uFine;
  return ramp(t + uShift) * (1. + fine*2.2);
}

void main(){
  vec2 frag = gl_FragCoord.xy;
  /* Colour times cover, all the way down: each layer goes over the ones behind it. */
  vec4 px = vec4(0.);
  if (uLayers != 2.) px = vec4(sky(frag), 1.);
  if (uLayers >= 2.) {
    vec2 uv = frag / uRes.y;
    for (int i = 0; i < ${RIDGES}; i++) {
      float fi = float(i);
      if (fi >= uCount) break;
      float depth = uCount > 1. ? fi / (uCount - 1.) : 1.;
      float base = mix(uTop, uBottom, depth) + uLift * (.35 + depth * .65);
      float sp = mix(.010, .026, depth);
      float x = uv.x * uScale * mix(1.1, .78, depth) + fi * 3.71 + uSeed;
      float h = base + ridge(x, fi, sp);
      float slope = (ridge(x + .02, fi, sp) - ridge(x - .02, fi, sp)) * 25.;
      float d = h - uv.y;
      /* The crest is not a cut line: it frays a little, as silk does. */
      float fray = (vnoise(vec2(uv.x*uScale*310. + fi*31., uTime*.2 + fi)) - .5) * .006
                 + (vnoise(vec2(uv.x*uScale*90. + fi*11., uTime*.12)) - .5) * .005;
      float a = smoothstep(-.006, .012, d + fray);
      float flow = fbm(vec2(x*1.1 + fi*5., d*6. - uTime*sp)) - .5;
      float streak = (fbm(vec2(x*1.7 + fi*2., d*64. + flow*3.)) - .5) * .09;
      float fine = (vnoise(vec2(x*2.6 + flow*2., d*460.)) - .5) * .04;
      float run = mix(uTone.z, uTone.w, depth);
      /* Light comes from the upper left: the side of a hill that faces it is paler. */
      float lit = clamp(slope, -1., 1.) * smoothstep(.34, .0, d);
      float t = mix(uTone.x, uTone.y, depth) + d * run * 2.4 - lit * abs(run) * .32 + flow*.14 + streak;
      vec3 rc = ramp(t) * (1. + fine);
      rc = mix(rc, uRim, smoothstep(uRimW, 0., d) * uRimK * (.5 + .5*vnoise(vec2(x*3., fi))));
      /* What stands in front shades what is behind it, softly. */
      float shade = smoothstep(-.18, .0, d);
      shade = shade * shade * .12;
      px = px * (1. - shade) + vec4(0., 0., 0., shade);
      px = px * (1. - a) + vec4(rc * a, a);
    }
    if (uGroundOn > .5) {
      float x = uv.x * uScale * .6 + uSeed + 7.;
      float h = uBottom * .3 + .05 * (sin(x*3.1 + uTime*.03) * .6 + (fbm(vec2(x*1.6, 4.)) - .5));
      float a = smoothstep(-.004, .01, h - uv.y);
      px = px * (1. - a) + vec4(uGround * a, a);
    }
  }
  px.rgb += (hash(frag) - .5) * (2.2 / 255.) * px.a;
  gl_FragColor = px;
}
`;
