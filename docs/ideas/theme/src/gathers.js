/* Many become one: strands in the paints of the classes run in, each for itself, and get their width where they come together.
   The silk of `ribbon.js` with one more row of numbers: gathers = [from, to, how far apart, 1 along the width or 2 down the height]. */
const GATHERS = (() => {
  const paints = ['web', 'files', 'letters', 'skills', 'services', 'computers', 'routines'].map(k => MEMBERS[k].paints)
  const v3 = h => 'vec3(' + [1, 3, 5].map(i => (parseInt(h.slice(i, i + 2), 16) / 255).toFixed(4)).join() + ')'
  const list = k => `vec3[${paints.length}](${paints.map(p => v3(p[k])).join()})`
  const swap = (s, a, b) => { if (s.split(a).length !== 2) throw Error('not once: ' + a); return s.replace(a, () => b) }
  return src => {
    let s = src
    s = swap(s, 'out vec4 o;', 'out vec4 o; uniform vec4 G; float gathered=1.;')
    s = swap(s, 'struct Hit {', `const vec3 BODY[${paints.length}]=${list(1)}; const vec3 SECOND[${paints.length}]=${list(2)};
float there(float u,float t,float per,out float id){
  float x=u+.018*(n2(vec2(u*11.,t*.7+3.))-.5), f=x*34.; id=floor(f);
  if(gathered>=1.) return 1.;
  float turn=fract(id*.61803+.37+seed*.13), wide=mix(.13,1.,clamp(gathered*1.5-turn*.5,0.,1.));
  float edge=.10+per*34., hair=.30*(n2(vec2(u*220.,t*1.6))-.5)*(1.-wide);
  return 1.-smoothstep(wide-edge*(1.-wide),wide+edge*(1.-wide)+1e-3,abs(fract(f)-.5)*2.+hair);
}
struct Hit {`)
    s = swap(s, 'B.z*sin(t*1.9), w=A.z;', 'B.z*sin(t*1.9), w=A.z*(1.+G.z*(1.-gathered));')
    s = swap(s, 'q3=q3*over+B0*.35*(1.-dif);', `float id; float is=there(u,t,per,id); int c7=int(mod(id*3.+1.,${paints.length}.));
      vec3 its=mix(lin(BODY[c7]),lin(SECOND[c7]),smoothstep(.2,.8,dif))*(.10+1.05*dif)*(1.+fi*D.w*2.2)+lin(SECOND[c7])*sheen*.35; its*=mix(.55,1.,smoothstep(0.,.45,gathered));
      q3=mix(its,q3,smoothstep(.35,1.,gathered));
      q3=q3*over+B0*.35*(1.-dif);`)
    s = swap(s, 'float a=a1*mix(.93,1.,dif)*pull(h.s,t,per);', 'float a=mix(smoothstep(0.,.02,u),a1,smoothstep(.4,1.,gathered))*mix(.93,1.,dif)*mix(1.,pull(h.s,t,per),G.w>.5?smoothstep(.2,.9,gathered):1.)*is;')
    s = swap(s, 'q=frame(q); float px', 'if(G.w>.5) gathered=smoothstep(G.x,G.y,G.w>1.5?p.y/size.y:p.x/size.x); q=frame(q); float px')
    return s
  }
})()
