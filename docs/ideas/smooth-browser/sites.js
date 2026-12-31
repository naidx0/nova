const { chromium } = require("playwright");
const S = [
 ["mail","#fff","#1a73e8","Harbour Mail",()=>list(["Your parcel arrives today|Post","Minutes of Tuesday|Mira","Invoice 2041|Printworks","Dinner on Friday?|Jonas","New sign-in on this device|Harbour","The keys are at the desk|Reception","Photos of the roof|Lena","Offer for the windows|Glass & Co"])],
 ["bank","#f6f8fa","#0b5d3b","Riverside Bank",()=>`<h1>Good morning</h1><div class=row><div class=card><small>Current account</small><h2>2,418.70</h2></div><div class=card><small>Savings</small><h2>11,050.00</h2></div></div>`+list(["Bakery Korn|- 4.20","Rent January|- 890.00","Printworks|- 126.40","Salary|+ 2,950.00","Train|- 49.00"])],
 ["wiki","#fff","#333","Tides - The Open Book",()=>`<h1>Tides</h1>`+para(9)],
 ["shop","#fff","#c2410c","Lamp and Linen",()=>`<h1>Lamps</h1><div class=row>${[1,2,3,4].map(n=>`<div class=card><div class=pic style="background:hsl(${n*70} 40% 70%)"></div><b>Lamp ${n}</b><p>${n*20+9}.00</p></div>`).join("")}</div>`],
 ["tickets","#101418","#7aa2f7","Fieldwork",()=>`<h1>This week</h1>`+list(["FW-311 The export stops at 10,000 rows|Doing","FW-309 Wrong total in the basket|Review","FW-305 Print view cuts the last line|To do","FW-298 Slow first page|To do"])],
 ["docs","#fff","#6d28d9","Paperclip Docs",()=>`<h1>Webhooks</h1>`+para(3)+`<pre>POST /hooks\n{ "event": "order.paid" }</pre>`+para(3)],
 ["video","#0f0f0f","#e11","Longplay",()=>`<div class=film>▶</div><h2>How a lighthouse is built</h2>`],
 ["news","#fffdf7","#111","The Morning Sheet",()=>`<h1>Harbour bridge opens a month early</h1>`+para(6)],
 ["calendar","#fff","#0f766e","Weekplan",()=>`<h1>January</h1><div class=grid>${Array.from({length:35},(_,n)=>`<div>${n%31+1}</div>`).join("")}</div>`],
 ["localhost","#fff","#444","Shop, local",()=>`<h1>Orders</h1>`+list(["#1042|paid","#1041|open","#1040|paid"])],
 ["signin","#eef2f7","#0b5d3b","Sign in - Riverside Bank",()=>`<div class=card style="width:320px;margin:120px auto"><h2>You were signed out</h2><p>Sign in to go on.</p><input value="ada"><input type=password><button>Sign in</button></div>`],
 ["pdf","#525659","#525659","Offer.pdf",()=>`<div style="background:#fff;width:640px;height:900px;margin:20px auto;padding:60px"><h1>Offer 2041</h1>${para(4)}</div>`],
];
const list = (a) => `<table>${a.map((l)=>{const [x,y]=l.split("|");return `<tr><td>${x}<td style="text-align:right;opacity:.6">${y}`;}).join("")}</table>`;
const para = (n) => Array.from({length:n},(_,i)=>`<p>${"The water rises twice a day and the harbour with it. Who waits for the right hour leaves without an oar. ".repeat(2+i%2)}</p>`).join("");
(async () => {
  const b = await chromium.launch(), p = await b.newPage({ viewport: { width: 1144, height: 756 }, deviceScaleFactor: 2 });
  for (const [id, bg, ink, name, body] of S) {
    const dark = /^#(10|0f|52)/.test(bg);
    await p.setViewportSize({ width: 1144, height: 756 });
    await p.setContent(`<style>body{margin:0;background:${bg};color:${dark?"#ddd":"#222"};font:16px/1.5 system-ui}header{background:${ink};color:#fff;padding:14px 40px;font-weight:600}main{padding:16px 40px}table{width:100%;border-collapse:collapse}td{border-bottom:1px solid #8884;padding:12px 4px}.row{display:flex;gap:20px}.card{background:#8881;border-radius:10px;padding:18px;flex:1}.pic{height:180px;border-radius:8px}.film{height:480px;background:#222;border-radius:12px;display:grid;place-items:center;font-size:80px;color:#fff}.grid{display:grid;grid-template-columns:repeat(7,1fr);gap:4px}.grid div{height:80px;background:#8882;padding:6px}pre{background:#8882;padding:14px}input,button{display:block;margin:10px 0;padding:8px;width:90%}</style><header>${name}</header><main>${body()}</main>`);
    await p.screenshot({ path: `${id}.png` });
    await p.setViewportSize({ width: 16, height: 16 });
    await p.setContent(`<body style="margin:0;background:${ink};color:#fff;font:bold 11px/16px system-ui;text-align:center">${name[0]}`);
    await p.screenshot({ path: `${id}-icon.png` });
  }
  await b.close();
})();
