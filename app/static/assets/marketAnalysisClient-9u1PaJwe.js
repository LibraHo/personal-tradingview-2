import{c as w}from"./createLucideIcon-D9U7vNsw.js";import{b as m}from"./browserModel-BZUTDzPc.js";import{s as l,c as p}from"./secureChart-DO9EYQ9z.js";/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const S=w("Plus",[["path",{d:"M5 12h14",key:"1ays0h"}],["path",{d:"M12 5v14",key:"s699le"}]]),f=l?"/api/trade/market-analysis":"/api/market-analysis";async function h(t){const e=await t.json().catch(()=>null);if(!t.ok||!e)throw Error(typeof(e==null?void 0:e.detail)=="string"?e.detail:t.status===401?"请在当前看盘入口重新登录。":"未收到分析服务的有效响应，请重试。");return e}function y(t,e){return new Promise((n,r)=>{t.throwIfAborted();const s=()=>{window.clearTimeout(o),r(t.reason)},o=window.setTimeout(()=>{t.removeEventListener("abort",s),n()},e);t.addEventListener("abort",s,{once:!0})})}function d(){const t="market-analysis-archive-key";let e=localStorage.getItem(t);return(!e||!/^[a-f0-9]{64}$/.test(e))&&(e=Array.from(crypto.getRandomValues(new Uint8Array(32)),n=>n.toString(16).padStart(2,"0")).join(""),localStorage.setItem(t,e)),{"X-Analysis-Archive":e}}async function k(t,e,n=!1){const r={"Content-Type":"application/json"};n&&Object.assign(r,d()),l&&(r["X-CSRF-Token"]=p());const{id:s}=await h(await fetch(f+"/jobs",{method:"POST",signal:e,headers:r,body:JSON.stringify(t)}));return s}async function b(t,e){return h(await fetch(f+"/archive"+t,{headers:d(),cache:"no-store",signal:e}))}async function A(t,e,n=!1){const r=f+"/jobs/"+encodeURIComponent(t),s=m();let o=0;for(;;){await y(e,1200);let a;try{a=await fetch(r,{signal:e,cache:"no-store"})}catch(c){if(e.aborted||s.report_poll_action(n,o++,-1)===3)throw c;continue}const u=s.report_poll_action(n,o,a.status);if(u===1){o++;continue}if(u===2)return b("/"+encodeURIComponent(t),e);const i=await h(a);if(o=0,i.state==="done")return i.result;if(i.state!=="running")throw Error(i.message||"分析失败，请重试。")}}async function C(t,e){const n=t.references??[],r=c=>j({...t,...c,preflight:!0},e);if(t.drawing_focus){const c=await r({expanded:!0});return e.throwIfAborted(),c.issues.length&&!window.confirm(c.issues.join(`
`)+`
已按扩展样本读取，是否使用现有数据继续？`)?null:{expanded:!0,references:n}}const s=await r({});if(e.throwIfAborted(),!s.issues.length)return{expanded:!1,references:n};const o=s.higher,a=o?[...n,o]:n,u="主周期最多 240 根"+(a.length?"，参考 "+a.join("、")+" 各最多 80 根":"")+(t.drawing_focus==="strokes"?"。缠论最多回看 639 根":"");if(!window.confirm(s.issues.join(`
`)+`

是否补取数据并继续？
`+u+"。取消将停止本次查询。"))return null;const i=await r({expanded:!0,references:a});return e.throwIfAborted(),i.issues.length&&!window.confirm(`补取后仍有以下限制
`+i.issues.join(`
`)+`
是否按现有样本继续？`)?null:{expanded:!0,references:a}}async function j(t,e,n=!1){return A(await k(t,e,n),e)}export{S as P,f as a,C as c,j as m,b as r,k as s,A as w};
