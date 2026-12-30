const http=require('http'),fs=require('fs');
const usage=JSON.parse(fs.readFileSync('../usage.json'));
// shift reset times relative to now like the app fixture (fixed instants fine)
const hist=JSON.parse(fs.readFileSync('hist.json'));
http.createServer((req,res)=>{
  const p=req.url.split('?')[0];
  const send=o=>{res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify(o))};
  if(p==='/api/usage')return send(usage);
  if(p==='/api/usage/history')return send({points:hist});
  if(p==='/api/v1/relay/status')return send({state:'online',relay_url:'https://relay.example',machine_name:'dev-mac',last_error:null});
  const o=http.request({host:'127.0.0.1',port:4141,path:req.url,method:req.method,headers:req.headers},r=>{res.writeHead(r.statusCode,r.headers);r.pipe(res)});
  o.on('error',()=>{res.writeHead(502);res.end()});req.pipe(o);
}).listen(4142);
