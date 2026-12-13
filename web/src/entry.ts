import {marketEntry} from './secureEntry';

// Verify the browser origin independently of the server's direct peer check.
const data=document.documentElement.dataset;
const query=new URLSearchParams(location.search);
if(data.relay==='1' && location.protocol==='https:' && data.publicOrigin===location.origin){
 const path=location.pathname.replace(/\/$/,'');
 if(path==='/trade'||(path==='/chart'&&(query.has('settings')||query.has('intent')||query.has('login')))){
  data.marketEntry='secure';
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
