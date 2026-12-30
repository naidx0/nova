/* The makers' own logos, in their own colours. */
{const cr=$('.s-used [aria-label="CodeRabbit"]');if(cr){cr.insertAdjacentHTML("beforebegin",`<span class=v-rab><span class="lo ow" aria-hidden=true>${RABBIT}</span></span>`);$(".v-rab").append(cr);
$$(".s-used .lo").forEach(e=>$$("[fill]",e).forEach(p=>{const c=p.getAttribute("fill");if(c!="none"&&e!=cr)p.style.fill=c}))}}
/* A window that plays its scenes one after the other, and round again, while one can see it. */
function plays(el,list){const app=new Live(el);let at=0,wait;
 const go=(l,i=0)=>{clearTimeout(wait);list=l;at=i;app.first=null;app.play(list[at])};
 app.onend=n=>{clearTimeout(wait);if(STILL||n!=list[at])return;wait=setTimeout(function g(){if(app.away||app.held)wait=setTimeout(g,400);else go(list,(at+1)%list.length)},2800)};
 app.byhand=app.onyes=()=>clearTimeout(wait);app.start(list[0]);
 /* A strip of it is enough to begin. */
 new IntersectionObserver(([e],ob)=>{if(e.isIntersecting){ob.disconnect();app.away=false;if(app.first)go(list)}}).observe(el);return go}
