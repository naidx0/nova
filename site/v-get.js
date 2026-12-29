/* Getting Nova. Every download button on the page knows which computer it is on, starts the real download and says what to do next. */
{const FROM="https://github.com/naidx0/nova/releases/latest/download/",HERE="https://www.trysequence.app";
const OS={mac:{name:"Mac",file:"Nova.dmg",cmd:`curl -fsSL ${FROM}install.sh | sh`,where:"Terminal",out:["Downloading Nova","Installed Nova.app"],
  then:"Open the file, then Nova. If your Mac stops it, press Open Anyway in System Settings, Privacy &amp; Security.",needs:"Mac with Apple silicon"},
 win:{name:"Windows",file:"Nova.exe",cmd:`irm ${FROM}install.ps1 | iex`,where:"PowerShell",out:["Downloading Nova","Installed Nova"],
  then:"Open Nova.exe. If Windows stops it, press More info, then Run anyway.",needs:"Windows 10 or 11"}};
const ua=navigator.userAgent,phone=/iPhone|iPad|Android/.test(ua)||(/Mac/.test(ua)&&navigator.maxTouchPoints>1),mine=/Windows/.test(ua)?"win":"mac",other=mine=="mac"?"win":"mac";
async function copy(b,text){let ok=true;try{await navigator.clipboard.writeText(text)}catch{ok=false}
 const old=b.innerHTML;if(b.dataset.busy)return;b.dataset.busy=1;b.innerHTML=ok?ICO.check+"Copied":"Could not copy";setTimeout(()=>{b.innerHTML=old;delete b.dataset.busy},1800)}
/* No pop-up. The button says that it downloads, and the line beside it says what to do next. */
function next(k,a){const o=OS[k];$$("a.get").forEach(b=>{b.innerHTML=ICO.check+"Downloading"});clearTimeout(next.t);next.t=setTimeout(()=>$$("a.get").forEach(b=>b.innerHTML=label),9000);
 const n=a.closest("small")||a.parentNode.querySelector("small")||a.closest("li")?.querySelector("p")||a.parentNode.nextElementSibling;if(n&&n.matches("small,p"))n.innerHTML=o.then}
const label=ICO.getit+"Download for "+OS[mine].name;
const wire=(a,k)=>{a.href=FROM+OS[k].file;a.addEventListener("click",()=>next(k,a))};
$$("a.get").forEach(a=>{const sm=a.classList.contains("sm");
 if(phone){a.textContent=sm?"Get Nova":"Send it to my computer";if(!sm)a.onclick=e=>{e.preventDefault();navigator.share?navigator.share({title:"Nova",url:HERE}).catch(()=>{}):copy(a,HERE)};return}
 a.innerHTML=label;wire(a,mine)});
$$(".alt").forEach(e=>{if(phone){e.textContent="For Mac and Windows.";return}
 e.innerHTML=`${OS[mine].needs}. Or <a>${OS[other].name}</a>.`;wire($("a",e),other)});
$$(".cpy").forEach(b=>{if(phone){b.remove();return}b.innerHTML=ICO.copy+"Copy the command";b.onclick=()=>copy(b,OS[mine].cmd)});
if($(".trm")){/* The three pictures. They play when they come into sight. */
const o=OS[mine],seen=(el,f)=>new IntersectionObserver((e,ob)=>{if(e[0].isIntersecting){ob.disconnect();f()}},{threshold:.5}).observe(el),nap=t=>new Promise(r=>setTimeout(r,t));
const trm=$(".trm");trm.innerHTML=`<header>${ICO.terminal}${o.where}</header><p class=c>${o.cmd.replace(FROM,"<wbr>"+FROM.replace("/releases","<wbr>/releases")+"<wbr>")}</p>${o.out.map(t=>`<p class=r>${t}</p>`).join("")}`;
const pln=$(".pln");pln.innerHTML=[["claude","Claude Code"],["codex","Codex"],["devin","Devin"],["grok","Grok"]].map(([i,n])=>`<div class="pl ${i}"><span class=i>${ICO[i]}</span>${n}<em><u>Add</u><u>${ICO.check}Added</u></em></div>`).join("");
const ask=$(".ask");ask.innerHTML=`<p><span>Nova, </span><i></i></p><div><small>On your computer</small><span class=go>${ICO.send}</span></div>`;
const SAY=["sort my inbox and answer Lena.","fix the double charge and show me.","search X and draft our post.","check the bank and match the invoices."],typed=$("p span",ask);
if(STILL){trm.classList.add("on");$$(".pl",pln).slice(0,2).forEach(p=>p.classList.add("on"));typed.textContent="Nova, "+SAY[0]}
else{seen(trm,()=>trm.classList.add("on"));seen(pln,async()=>{for(const p of $$(".pl",pln).slice(0,2)){await nap(650);p.classList.add("on")}});
 let see=false;new IntersectionObserver(e=>see=e[0].isIntersecting).observe(ask);
 (async()=>{for(let n=0;;n=(n+1)%SAY.length){while(!see)await nap(400);for(let i=0;i<=SAY[n].length;i++){typed.textContent="Nova, "+SAY[n].slice(0,i);await nap(34)}ask.classList.add("sent");await nap(2100);ask.classList.remove("sent")}})()}}
/* v-desktop.html#after shows what one sees after the press, without a download. */
if(phone&&$(".v-start"))$(".v-start li>p").textContent="Open the link on your Mac or PC.";
if(location.hash=="#after")$$("a.get").forEach(a=>next(mine,a));}
