import{a as T,r as d}from"./index-oYWYfcD8.js";var _={exports:{}},i={};/**
 * @license React
 * react-dom.production.js
 *
 * Copyright (c) Meta Platforms, Inc. and affiliates.
 *
 * This source code is licensed under the MIT license found in the
 * LICENSE file in the root directory of this source tree.
 */var E;function h(){if(E)return i;E=1;var f=T();function a(r){var e="https://react.dev/errors/"+r;if(1<arguments.length){e+="?args[]="+encodeURIComponent(arguments[1]);for(var t=2;t<arguments.length;t++)e+="&args[]="+encodeURIComponent(arguments[t])}return"Minified React error #"+r+"; visit "+e+" for the full message or use the non-minified dev environment for full errors and additional helpful warnings."}function c(){}var n={d:{f:c,r:function(){throw Error(a(522))},D:c,C:c,L:c,m:c,X:c,S:c,M:c},p:0,findDOMNode:null},y=Symbol.for("react.portal"),u=Symbol.for("react.recoverable"),l=Symbol.for("react.optimistic_key");function m(r,e,t){var o=3<arguments.length&&arguments[3]!==void 0?arguments[3]:null;return{$$typeof:y,key:o==null?null:o===l?l:""+o,children:r,containerInfo:e,implementation:t}}var g=f.__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE;function s(r,e){if(r==="font")return"";if(typeof e=="string")return e==="use-credentials"?e:""}return i.__DOM_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE=n,i.browser=function(r){return{$$typeof:u,_reason:r}},i.createPortal=function(r,e){var t=2<arguments.length&&arguments[2]!==void 0?arguments[2]:null;if(!e||e.nodeType!==1&&e.nodeType!==9&&e.nodeType!==11)throw Error(a(299));return m(r,e,null,t)},i.flushSync=function(r){var e=g.T,t=n.p;try{if(g.T=null,n.p=2,r)return r()}finally{g.T=e,n.p=t,n.d.f()}},i.preconnect=function(r,e){typeof r=="string"&&(e?(e=e.crossOrigin,e=typeof e=="string"?e==="use-credentials"?e:"":void 0):e=null,n.d.C(r,e))},i.prefetchDNS=function(r){typeof r=="string"&&n.d.D(r)},i.preinit=function(r,e){if(typeof r=="string"&&e&&typeof e.as=="string"){var t=e.as,o=s(t,e.crossOrigin),v=typeof e.integrity=="string"?e.integrity:void 0,O=typeof e.fetchPriority=="string"?e.fetchPriority:void 0;t==="style"?n.d.S(r,typeof e.precedence=="string"?e.precedence:void 0,{crossOrigin:o,integrity:v,fetchPriority:O}):t==="script"&&n.d.X(r,{crossOrigin:o,integrity:v,fetchPriority:O,nonce:typeof e.nonce=="string"?e.nonce:void 0})}},i.preinitModule=function(r,e){if(typeof r=="string")if(typeof e=="object"&&e!==null){if(e.as==null||e.as==="script"){var t=s(e.as,e.crossOrigin);n.d.M(r,{crossOrigin:t,integrity:typeof e.integrity=="string"?e.integrity:void 0,nonce:typeof e.nonce=="string"?e.nonce:void 0,fetchPriority:typeof e.fetchPriority=="string"?e.fetchPriority:void 0})}}else e==null&&n.d.M(r)},i.preload=function(r,e){if(typeof r=="string"&&typeof e=="object"&&e!==null&&typeof e.as=="string"){var t=e.as,o=s(t,e.crossOrigin);n.d.L(r,t,{crossOrigin:o,integrity:typeof e.integrity=="string"?e.integrity:void 0,nonce:typeof e.nonce=="string"?e.nonce:void 0,type:typeof e.type=="string"?e.type:void 0,fetchPriority:typeof e.fetchPriority=="string"?e.fetchPriority:void 0,referrerPolicy:typeof e.referrerPolicy=="string"?e.referrerPolicy:void 0,imageSrcSet:typeof e.imageSrcSet=="string"?e.imageSrcSet:void 0,imageSizes:typeof e.imageSizes=="string"?e.imageSizes:void 0,media:typeof e.media=="string"?e.media:void 0})}},i.preloadModule=function(r,e){if(typeof r=="string")if(e){var t=s(e.as,e.crossOrigin);n.d.m(r,{as:typeof e.as=="string"&&e.as!=="script"?e.as:void 0,crossOrigin:t,integrity:typeof e.integrity=="string"?e.integrity:void 0,nonce:typeof e.nonce=="string"?e.nonce:void 0,fetchPriority:typeof e.fetchPriority=="string"?e.fetchPriority:void 0})}else n.d.m(r)},i.requestFormReset=function(r){n.d.r(r)},i.unstable_batchedUpdates=function(r,e){return r(e)},i.useFormState=function(r,e,t){return g.H.useFormState(r,e,t)},i.useFormStatus=function(){return g.H.useHostTransitionStatus()},i.version="19.3.1",i}var R;function p(){if(R)return _.exports;R=1;function f(){if(!(typeof __REACT_DEVTOOLS_GLOBAL_HOOK__>"u"||typeof __REACT_DEVTOOLS_GLOBAL_HOOK__.checkDCE!="function"))try{__REACT_DEVTOOLS_GLOBAL_HOOK__.checkDCE(f)}catch(a){console.error(a)}}return f(),_.exports=h(),_.exports}/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const C=f=>f.replace(/([a-z0-9])([A-Z])/g,"$1-$2").toLowerCase(),S=(...f)=>f.filter((a,c,n)=>!!a&&a.trim()!==""&&n.indexOf(a)===c).join(" ").trim();/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */var P={xmlns:"http://www.w3.org/2000/svg",width:24,height:24,viewBox:"0 0 24 24",fill:"none",stroke:"currentColor",strokeWidth:2,strokeLinecap:"round",strokeLinejoin:"round"};/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const A=d.forwardRef(({color:f="currentColor",size:a=24,strokeWidth:c=2,absoluteStrokeWidth:n,className:y="",children:u,iconNode:l,...m},g)=>d.createElement("svg",{ref:g,...P,width:a,height:a,stroke:f,strokeWidth:n?Number(c)*24/Number(a):c,className:S("lucide",y),...m},[...l.map(([s,r])=>d.createElement(s,r)),...Array.isArray(u)?u:[u]]));/**
 * @license lucide-react v0.468.0 - ISC
 *
 * This source code is licensed under the ISC license.
 * See the LICENSE file in the root directory of this source tree.
 */const L=(f,a)=>{const c=d.forwardRef(({className:n,...y},u)=>d.createElement(A,{ref:u,iconNode:a,className:S(`lucide-${C(f)}`,n),...y}));return c.displayName=`${f}`,c};export{L as c,p as r};
