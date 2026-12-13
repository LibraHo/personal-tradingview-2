import{r as c}from"./index-oYWYfcD8.js";import{b as y}from"./browserModel-j8C5rL8G.js";import{s as w,g as b}from"./secureChart-C_fhiWd2.js";/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const k=e=>e.replace(/([a-z0-9])([A-Z])/g,"$1-$2").toLowerCase(),d=(...e)=>e.filter((t,r,o)=>!!t&&t.trim()!==""&&o.indexOf(t)===r).join(" ").trim();/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */var A={xmlns:"http://www.w3.org/2000/svg",width:24,height:24,viewBox:"0 0 24 24",fill:"none",stroke:"currentColor",strokeWidth:2,strokeLinecap:"round",strokeLinejoin:"round"};/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const C=c.forwardRef(({color:e="currentColor",size:t=24,strokeWidth:r=2,absoluteStrokeWidth:o,className:n="",children:a,iconNode:i,...u},s)=>c.createElement("svg",{ref:s,...A,width:t,height:t,stroke:e,strokeWidth:o?Number(r)*24/Number(t):r,className:d("lucide",n),...u},[...i.map(([f,p])=>c.createElement(f,p)),...Array.isArray(a)?a:[a]]));/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const L=(e,t)=>{const r=c.forwardRef(({className:o,...n},a)=>c.createElement(C,{ref:a,iconNode:t,className:d(`lucide-${k(e)}`,o),...n}));return r.displayName=`${e}`,r},m=w?"/api/trade/market-analysis":"/api/market-analysis";async function l(e){const t=await e.json().catch(()=>null);if(!e.ok||!t)throw Error(typeof(t==null?void 0:t.detail)=="string"?t.detail:e.status===401?"请在当前看盘入口重新登录。":"未收到分析服务的有效响应，请重试。");return t}function g(e,t){return new Promise((r,o)=>{e.throwIfAborted();const n=()=>{window.clearTimeout(a),o(e.reason)},a=window.setTimeout(()=>{e.removeEventListener("abort",n),r()},t);e.addEventListener("abort",n,{once:!0})})}function h(){const e="market-analysis-archive-key";let t=localStorage.getItem(e);return(!t||!/^[a-f0-9]{64}$/.test(t))&&(t=Array.from(crypto.getRandomValues(new Uint8Array(32)),r=>r.toString(16).padStart(2,"0")).join(""),localStorage.setItem(e,t)),{"X-Analysis-Archive":t}}async function v(e,t,r=!1){const o={"Content-Type":"application/json"};r&&Object.assign(o,h()),w&&(o["X-CSRF-Token"]=b());const{id:n}=await l(await fetch(m+"/jobs",{method:"POST",signal:t,headers:o,body:JSON.stringify(e)}));return n}async function j(e,t){return l(await fetch(m+"/archive"+e,{headers:h(),cache:"no-store",signal:t}))}async function E(e,t,r=!1){const o=m+"/jobs/"+encodeURIComponent(e),n=y();let a=0;for(;;){await g(t,1200);let i;try{i=await fetch(o,{signal:t,cache:"no-store"})}catch(f){if(t.aborted||n.report_poll_action(r,a++,-1)===3)throw f;continue}const u=n.report_poll_action(r,a,i.status);if(u===1){a++;continue}if(u===2)return j("/"+encodeURIComponent(e),t);const s=await l(i);if(a=0,s.state==="done")return s.result;if(s.state!=="running")throw Error(s.message||"分析失败，请重试。")}}async function x(e,t){return E(await v(e,t),t)}export{m as a,L as c,x as m,j as r,v as s,E as w};
