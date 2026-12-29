/* The mark. At rest: the logo, laid out in circles (up to 30 px it is solid). At work it stays the logo and makes one motion
   that never ends: it rolls round its lying axis, the left side first and the rest after it, as when one wrings a cloth, and
   while it does it goes slowly round. A small one is wrung harder, so that it is never seen flat. Each half turn shows the logo again, a little longer than the way between. Nearer
   circles are bigger and brighter. No stops, no ball.
   mark(canvas, seconds, {size, busy, ink}) */
const BLADES=[[[18.86,50],[50,18.86],[34.37,4]],[[50,18.86],[65.63,4],[73.12,21.14]],[[50,18.86],[81.14,50],[96,34.37]],[[81.14,50],[96,65.63],[78.86,73.12]],[[81.14,50],[50,81.14],[65.63,96]],[[50,81.14],[34.37,96],[26.88,78.86]],[[50,81.14],[18.86,50],[4,65.63]],[[18.86,50],[4,34.37],[21.14,26.88]]].map(b=>b.map(p=>p.map(v=>(v-50)/50)));
const STEP=s=>s<=70?.098:.064,SETS={};
/* Up to 30 each blade has 3 circles, from 21 on 6; above that a square grid lies over the logo, like the dots of a print. */
function dots(size){const small=size<=30,g=small?(size<=20?2:3):STEP(size);if(SETS[g])return SETS[g];const d=[];
 const inside=(t,x,y)=>{let least=9;for(let i=0;i<3;i++){const[a,b]=t[i],[c,e]=t[(i+1)%3],[f,h]=t[(i+2)%3],l=Math.hypot(c-a,e-b),q=((c-a)*(y-b)-(e-b)*(x-a))/l,o=(c-a)*(h-b)-(e-b)*(f-a);least=Math.min(least,q*Math.sign(o))}return least};
 const put=(x,y,k)=>d.push({r:Math.hypot(x,y),a:Math.atan2(y,x),k});
 if(small)BLADES.forEach(([a,b,c],k)=>{for(let i=0;i<g;i++)for(let j=0;j<=i;j++){const u=(i+.62)/g*.92,e=.5+(i?j/i-.5:0)*.7,p=q=>a[q]*(1-u)+(b[q]*(1-e)+c[q]*e)*u;put(p(0),p(1),k)}});
 else{const n=Math.ceil(1/g);for(let i=-n;i<n;i++)for(let j=-n;j<n;j++){const x=(i+.5)*g,y=(j+.5)*g,k=BLADES.findIndex(t=>inside(t,x,y)>-.012);if(k>=0)put(x,y,k)}}
 return SETS[g]=d}
/* half a turn takes HALF seconds; it slows where the logo is seen, but never stands */
const HALF=4,roll=u=>Math.PI*(u-.82*Math.sin(u*Math.PI*2)/(Math.PI*2));
function mark(c,t,{size=20,busy=1,ink=[245,245,245]}={}){
 const D=Math.min(3,devicePixelRatio||1),W=Math.round(size*D);if(c.width!==W){c.width=c.height=W;c.style.width=c.style.height=size+'px'}
 const x=c.getContext('2d'),small=size<=30;x.clearRect(0,0,W,W);x.fillStyle=`rgb(${ink})`;
 if(small&&!busy){for(const b of BLADES){x.beginPath();b.forEach(([a,e],i)=>x[i?'lineTo':'moveTo']((a+1)/2*W,(e+1)/2*W));x.closePath();x.fill()}return}
 const R=W*(busy?.43:small?.46:.485),r0=small?W*(size<=20?.054:.04):R*STEP(size)*.4;
 const spin=t*.22*busy,lean=.3*busy,way=-t*.3;
 const cl=Math.cos(lean),sl=Math.sin(lean),ax=Math.cos(way),ay=Math.sin(way);
 for(const p of set(size)){const a=p.a+spin,X=p.r*Math.cos(a),y=p.r*Math.sin(a),f=busy*roll(t/HALF-(X+1)*(small?.5:.3)),Y=y*Math.cos(f),z=-y*Math.sin(f),d=X*ax+Y*ay,q=1-cl;
  const px=X*cl+ay*z*sl+ax*d*q,py=Y*cl-ax*z*sl+ay*d*q,pz=z*cl+(ax*Y-ay*X)*sl,near=1/(1-pz*.22),lit=busy?Math.max(.2,Math.min(1,.66+.62*pz)):1;
  x.globalAlpha=lit;x.beginPath();x.arc(W/2+px*near*R,W/2+py*near*R,r0*(busy?.72+.42*lit:1),0,7);x.fill()}
 x.globalAlpha=1}
const set=dots;
