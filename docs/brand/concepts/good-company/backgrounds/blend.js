/* The blended sky: a soft diagonal gradient pulled into a slow swirl, with silky streaks along the flow.
   No brush marks. Pure Node, no dependencies: writes a 24-bit BMP. Usage: node blend.js day|night out.bmp [width] */
const fs=require('fs');
function mulberry(a){return function(){a|=0;a=a+0x6D2B79F5|0;let t=Math.imul(a^a>>>15,1|a);t=t+Math.imul(t^t>>>7,61|t)^t;return((t^t>>>14)>>>0)/4294967296}}
function makeNoise(seed){const r=mulberry(seed),P=new Float32Array(65536);for(let i=0;i<65536;i++)P[i]=r();
  const h=(x,y)=>P[((x&255)<<8|(y&255))];const f=t=>t*t*t*(t*(t*6-15)+10);
  return function(x,y){const xi=Math.floor(x),yi=Math.floor(y),u=f(x-xi),v=f(y-yi);
    const a=h(xi,yi),b=h(xi+1,yi),c=h(xi,yi+1),d=h(xi+1,yi+1);return a+(b-a)*u+(c-a)*v+(a-b-c+d)*u*v}}
function fbm(n,x,y,o){let s=0,a=.5,t=0;for(let i=0;i<o;i++){s+=a*n(x,y);t+=a;x=x*2.03+17.1;y=y*2.03+9.7;a*=.5}return s/t}
const hex=h=>[1,3,5].map(i=>parseInt(h.slice(i,i+2),16));
function ramp(stops,t){t=Math.max(0,Math.min(1,t));for(let i=1;i<stops.length;i++){if(t<=stops[i][0]){const a=stops[i-1],b=stops[i];let k=(t-a[0])/(b[0]-a[0]);k=k*k*(3-2*k);return a[1].map((v,j)=>v+(b[1][j]-v)*k)}}return stops[stops.length-1][1]}
const PRE={
  day:{seed:11,angle:27,swirl:1.2,cx:.56,cy:.5,sig:.6,warp:.36,streak:.085,fine:.026,t0:-.12,span:2.0,
    stops:[[0,'#3f93e0'],[.12,'#4ea7f0'],[.30,'#7cc4ff'],[.47,'#bfe1ff'],[.59,'#eff6ff'],[.69,'#fff2ea'],[.80,'#ffdcc8'],[.93,'#ffc7aa'],[1,'#ffbd9c']]},
  night:{seed:23,angle:27,swirl:1.2,cx:.56,cy:.5,sig:.6,warp:.36,streak:.07,fine:.02,t0:-.12,span:2.0,
    stops:[[0,'#2a73b3'],[.1,'#1d5c94'],[.22,'#123a5e'],[.36,'#0e2233'],[.52,'#0c0c0c'],[.7,'#0c0c0c'],[.78,'#1d1614'],[.85,'#4c2f24'],[.9,'#b98062'],[.94,'#5c382a'],[1,'#241a17']]}
};
function render(name,W){const o=PRE[name],H=Math.round(W*9/16),n1=makeNoise(o.seed),n2=makeNoise(o.seed+101),n3=makeNoise(o.seed+202),rnd=mulberry(o.seed+7);
  const stops=o.stops.map(s=>[s[0],hex(s[1])]),asp=W/H,ca=Math.cos(o.angle*Math.PI/180),sa=Math.sin(o.angle*Math.PI/180);
  const row=(W*3+3)&~3,buf=Buffer.alloc(54+row*H);buf.write('BM');buf.writeUInt32LE(buf.length,2);buf.writeUInt32LE(54,10);buf.writeUInt32LE(40,14);buf.writeInt32LE(W,18);buf.writeInt32LE(-H,22);buf.writeUInt16LE(1,26);buf.writeUInt16LE(24,28);buf.writeUInt32LE(row*H,34);
  for(let y=0;y<H;y++){for(let x=0;x<W;x++){
    let px=x/H,py=y/H;                       /* units of height, so shapes do not stretch */
    const dx=px-o.cx*asp,dy=py-o.cy,r2=dx*dx+dy*dy,th=o.swirl*Math.exp(-r2/(o.sig*o.sig)),ct=Math.cos(th),st=Math.sin(th);
    px=o.cx*asp+dx*ct-dy*st;py=o.cy+dx*st+dy*ct;    /* the swirl */
    const along=px*ca-py*sa,across=px*sa+py*ca;     /* flow axes */
    const w1=fbm(n1,along*.55+3,across*1.5+1,4)-.5,w2=fbm(n2,along*.5+9,across*1.3+4,4)-.5;
    const a2=along+w1*.9,c2=across+w2*o.warp*1.6;
    let t=(c2-o.t0)/o.span+ (fbm(n1,a2*.7,c2*3.2,4)-.5)*o.warp;        /* the blend */
    t+=(fbm(n2,a2*.9+5,c2*26,3)-.5)*o.streak;                             /* silky streaks */
    const fine=(fbm(n3,a2*1.4,c2*150,2)-.5)*o.fine;                       /* hair-fine lines */
    const c=ramp(stops,t),g=(rnd()-.5)*2.2,L=1+fine*2.2,i=54+y*row+x*3;
    buf[i]=Math.max(0,Math.min(255,c[2]*L+g));buf[i+1]=Math.max(0,Math.min(255,c[1]*L+g));buf[i+2]=Math.max(0,Math.min(255,c[0]*L+g))}}
  return buf}
if(require.main===module){const [,,name,out,w]=process.argv;fs.writeFileSync(out,render(name,+w||1600))}
module.exports={PRE,render};
