import {browserInstance} from './browserModel';

type EntryKernel={
 memory:WebAssembly.Memory;
 entry_input(size:number):number;
 entry_route(pathLength:number,viewLength:number,intent:boolean,publicEntry:boolean):number;
 entry_origin(https:boolean,http:boolean,authenticated:boolean,sameLan:boolean,configured:boolean):number;
};
let kernel:EntryKernel;
function input(...values:string[]){
 kernel??=browserInstance() as unknown as EntryKernel;
 const encoder=new TextEncoder(),parts=values.map(v=>encoder.encode(v));
 const size=parts.reduce((total,p)=>total+p.length,0);
 const address=kernel.entry_input(size),dest=new Uint8Array(kernel.memory.buffer,address,size);
 let offset=0;
 for(const part of parts){dest.set(part,offset);offset+=part.length}
 return parts;
}

export function marketEntry(path:string,query:URLSearchParams,publicEntry:boolean){
 if(path.replace(/\/$/,'')==='/chart'&&!query.has('intent')){
   if(query.get('view')==='api')return 4;
   if(publicEntry&&['cache','agents','notifications','connection'].includes(query.get('settings')||'')&&!query.has('view'))return 0;
 }
 const [route,view]=input(path.replace(/\/$/,''),query.get('view')??'',query.get('settings')??'');
 return kernel.entry_route(route.length,view.length,query.has('intent'),publicEntry);
}

export function secureEntryOrigin(current:string,authenticatedEntry:boolean,lanOrigin='',publicOrigin='') {
 const page=new URL(current);
 // On an authenticated HTTPS page the configured fallbacks are never parsed.
 // Review HTTPS is forwarded to the workstation, even when charts use the LAN relay.
 if(page.protocol==='http:' && page.port==='28088' && lanOrigin==='https://127.0.0.1:28443'){
   return lanOrigin;
 }
 const lan=lanOrigin&&!(authenticatedEntry&&page.protocol==='https:')?new URL(lanOrigin):null;
 input(page.hostname.toLowerCase());
 switch(kernel.entry_origin(page.protocol==='https:',page.protocol==='http:',authenticatedEntry,lan?.hostname===page.hostname,Boolean(publicOrigin))){
  case 0:return page.origin;
  case 1:
   page.protocol='https:';
   page.port=lan?lan.port:'8443';
   return page.origin;
  case 2:return new URL(publicOrigin).origin;
  default:
   page.protocol='https:';
   page.port=page.port==='8088'?'8443':'';
   return page.origin;
 }
}
