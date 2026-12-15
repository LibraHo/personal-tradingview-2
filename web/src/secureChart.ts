import {secureEntryOrigin} from './secureEntry';
export const secureChart=location.pathname.replace(/\/$/,'')==='/chart' && document.documentElement.dataset.marketEntry!=='public';
const entry=document.documentElement.dataset;
const localTls=entry.lanTls==='1'&&location.protocol==='https:';
export const tradingOrigin=localTls?location.origin:secureEntryOrigin(location.href,entry.marketEntry!=='public',entry.lanOrigin,entry.publicOrigin);

export const gatewayNotice='当前远程地址只提供看盘。后台登录需要极空间转发到 NAS 的 HTTPS 8443 安全入口。';
export const inlineLogin=entry.marketEntry==='public'&&(localTls||(entry.relay==='1'&&location.protocol==='https:'&&entry.publicOrigin===location.origin));
export const missingGateway=entry.marketEntry==='public'&&tradingOrigin===location.origin&&!inlineLogin;
export let secureSettings=secureChart;
export function setSettingsSession(token:string){
 if(inlineLogin){secureSettings=!!token;setChartCsrf(token)}
}
let csrf='';
export function setChartCsrf(value:string){csrf=value}
export function getChartCsrf(){return csrf}
// Keep trade requests on their existing origin and authentication path.
// Only the chart's API calls use the authenticated, read-only-service gateway.
if(secureChart){
 const originalFetch=window.fetch.bind(window);
 window.fetch=(input:RequestInfo|URL,init?:RequestInit)=>{
  if(typeof input==='string'&&input.startsWith('/api/')&&!input.startsWith('/api/trade/')){
   const headers=new Headers(init?.headers);
   if(init?.method&&!['GET','HEAD'].includes(init.method.toUpperCase()))headers.set('X-CSRF-Token',csrf);
   return originalFetch('/api/market/'+input.slice(5),{...init,headers});
  }
  return originalFetch(input,init);
 };
}
