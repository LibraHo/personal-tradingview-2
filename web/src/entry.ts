import {marketEntry} from './secureEntry';

// Verify the browser origin independently of the server's direct peer check.
const data=document.documentElement.dataset;
const query=new URLSearchParams(location.search);
async function start(){
 // Probe before mounting so an untrusted NAS certificate cannot strand the chart.
 if(data.lanUpgrade==='1' && location.protocol==='http:' && location.port==='8088' &&
    data.lanOrigin==='https://'+location.hostname+':8443' && ['/', '/chart'].includes(location.pathname)){
  const target=new URL(location.href);
  target.protocol='https:';
  try{
   await fetch(new URL('/chart',target),{mode:'no-cors',credentials:'omit',cache:'no-store',redirect:'error',signal:AbortSignal.timeout(2500)});
   location.replace(target.href);
   return;
  }catch{/* Public charts remain available without a trusted TLS connection. */}
 }
 if(location.protocol==='https:' && (data.lanTls==='1'||(data.relay==='1' && data.publicOrigin===location.origin))){
 const path=location.pathname.replace(/\/$/,'');
 if(path==='/trade'||(path==='/chart'&&(query.has('intent')||query.has('login')))){
  data.marketEntry='secure';
 }
  const original=window.fetch.bind(window);
  window.fetch=(input,init)=>{
   const url=new URL(input instanceof Request?input.url:input,location.href);
   if(url.origin===location.origin && /^\/api\/(trade|market)\//.test(url.pathname)){
    const headers=new Headers(init?.headers??(input instanceof Request?input.headers:undefined));
    headers.set('X-Market-Relay',location.origin);
    return original(input,{...init,headers,redirect:'error'});
   }
   return original(input,init);
  };
}

const view=marketEntry(location.pathname,new URLSearchParams(location.search),document.documentElement.dataset.marketEntry==='public');
if(view===4){
 void import('./RouteGuide').then(({mountRoutes})=>mountRoutes(document.getElementById('root')!));
}else if(view===1){
 void import('./indicatorLibrary').then(({mountGuide})=>mountGuide(document.getElementById('root')!));
}else if(view===2){
 void import('./publicTradeEntry').then(({mountPublicEntry})=>mountPublicEntry(document.getElementById('root')!));
}else if(view===3){
 void import('./secureLoginEntry').then(({mountSecureLogin})=>mountSecureLogin(document.getElementById('root')!,
   async auth=>(await import('./main')).mountMain(auth)));
}else{
 void import('./main').then(({mountMain})=>mountMain());
}

}
void start();
