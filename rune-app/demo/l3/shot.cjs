const {spawn}=require('child_process'),fs=require('fs');
const CH='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{
 const prof=fs.mkdtempSync(__dirname+'/chrome-');
 const c=spawn(CH,['--headless=new','--remote-debugging-port=9333','--user-data-dir='+prof,'--no-first-run','about:blank'],{stdio:'ignore'});
 await sleep(3000);
 const tabs=await (await fetch('http://127.0.0.1:9333/json')).json();
 const ws=new WebSocket(tabs.find(t=>t.type==='page').webSocketDebuggerUrl);
 await new Promise(r=>ws.onopen=r);
 let id=0;const pend={};
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id&&pend[m.id]){pend[m.id](m.result);delete pend[m.id]}};
 const cmd=(method,params={})=>new Promise(r=>{const i=++id;pend[i]=r;ws.send(JSON.stringify({id:i,method,params}))});
 const ev=async x=>(await cmd('Runtime.evaluate',{expression:x,returnByValue:true,awaitPromise:true})).result?.value;
 const snap=async f=>{const r=await cmd('Page.captureScreenshot',{format:'png'});fs.writeFileSync(f,Buffer.from(r.data,'base64'))};
 for(const theme of ['dark','light']) for(const [n,w,h] of [['wide',1200,800],['phone',390,800]]){
  await cmd('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:2,mobile:w<500});
  await cmd('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:theme}]});
  await cmd('Page.navigate',{url:'http://127.0.0.1:4142/'});
  await sleep(5000);
  await ev(`localStorage.setItem('theme','${theme}')`);
  await ev(`(()=>{const b=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()==='Skip');if(b)b.click()})()`);
  await sleep(3000);
  await snap(`web-${n}-${theme}.png`);
  if(n==='wide'){
   const pos=await ev(`(()=>{const e=[...document.querySelectorAll('span,div')].filter(e=>e.children.length===0&&/^84%$/.test(e.textContent.trim())).pop();if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
   console.log('pos',pos);
   if(pos){for(const t of ['mousePressed','mouseReleased'])await cmd('Input.dispatchMouseEvent',{type:t,x:pos[0],y:pos[1],button:'left',clickCount:1});}
   await sleep(1500);
   await snap(`web-popover-${theme}.png`);
  }
 }
 c.kill();try{fs.rmSync(prof,{recursive:true,force:true,maxRetries:5})}catch{};process.exit(0);
})();
