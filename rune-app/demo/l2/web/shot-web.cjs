// usage: node shot-web.cjs <dir-with-web-token.txt> <out-dir>  (web UI on :5174 -> daemon :4141)
// writes web-{wide,drawer}-{dark,light}.png and web-hover-dark.png into <out-dir>
const {spawn}=require('child_process'),fs=require('fs'),path=require('path');
const CH='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const URL='http://127.0.0.1:5174/', OUT=path.resolve(process.argv[3]||'.'), TOK=path.resolve(process.argv[2]||'.');
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{
 const prof=fs.mkdtempSync(path.join(OUT,'chrome-'));
 const c=spawn(CH,['--headless=new','--remote-debugging-port=9334','--user-data-dir='+prof,'--no-first-run','about:blank'],{stdio:'ignore'});
 await sleep(3000);
 const tabs=await (await fetch('http://127.0.0.1:9334/json')).json();
 const ws=new WebSocket(tabs.find(t=>t.type==='page').webSocketDebuggerUrl);
 await new Promise(r=>ws.onopen=r);
 let id=0;const pend={};
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id&&pend[m.id]){pend[m.id](m.result);delete pend[m.id]}};
 const cmd=(method,params={})=>new Promise(r=>{const i=++id;pend[i]=r;ws.send(JSON.stringify({id:i,method,params}))});
 const ev=async x=>(await cmd('Runtime.evaluate',{expression:x,returnByValue:true,awaitPromise:true})).result?.value;
 const snap=async f=>{const r=await cmd('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(OUT,f),Buffer.from(r.data,'base64'))};
 const click=(sel,txt)=>ev(`(()=>{const e=[...document.querySelectorAll('${sel}')].find(b=>${txt?`b.textContent.trim()==='${txt}'`:'true'});if(e){e.click();return true}return false})()`);
 for(const theme of ['dark','light']) for(const [n,w,h,mob] of [['wide',1440,900,false],['drawer',390,844,true]]){
  await cmd('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:1.5,mobile:mob});
  await cmd('Emulation.setTouchEmulationEnabled',{enabled:mob});
  await cmd('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:theme}]});
  await cmd('Page.navigate',{url:URL});
  await sleep(3000);
  const tok=fs.readFileSync(path.join(TOK,'web-token.txt'),'utf8').trim();
  await ev(`localStorage.setItem('mahcode.servers.v1',JSON.stringify([{id:'local',name:'Local',baseUrl:'${URL.replace(/\/$/,'')}',hasToken:true,rememberToken:true}]));localStorage.setItem('mahcode.selectedServer.v1','local');localStorage.setItem('mahcode.token.v1.local','${tok}')`);
  await ev(`localStorage.setItem('mahcode.settings.v1',JSON.stringify({theme:'${theme}',fontSize:'default',sendOnEnter:true}))`);
  await cmd('Page.navigate',{url:URL});
  await sleep(3000);
  await click('button','Skip');
  await sleep(1500);
  const gard=`(()=>{const e=[...document.querySelectorAll('*')].filter(e=>e.children.length===0&&e.textContent.trim()==='Gardener'&&e.getClientRects().length).pop();if(e){e.click();return true}return false})()`;
  if(mob){ await click('[aria-label="Open menu"]'); await sleep(1200);}
  await ev(gard); await sleep(2000);
  await ev(`document.querySelectorAll('*').forEach(e=>{if(e.scrollTop>0)e.scrollTop=0})`); await sleep(500);
  if(n==='drawer'){ await click('[aria-label="Open menu"]'); await sleep(1200);}
  await snap(`web-${n}-${theme}.png`);
  if(n==='wide' && theme==='dark'){
   const box=await ev(`(()=>{const e=[...document.querySelectorAll('[data-bot-id]')][0];if(!e)return null;const r=e.getBoundingClientRect();return {x:r.left+r.width/2,y:r.top+r.height/2}})()`);
   if(box){
    await cmd('Input.dispatchMouseEvent',{type:'mouseMoved',x:box.x,y:box.y});
    await sleep(400);
    await snap('web-hover-dark.png');
   }
  }
  console.log(n,theme);
 }
 c.kill();await sleep(500);try{fs.rmSync(prof,{recursive:true,force:true,maxRetries:5})}catch{};process.exit(0);
})();
