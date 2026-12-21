import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {readBarSnapshot,BarConnectionError}=await loadTS('readBarSnapshot');
const url='/api/bars?adjustment=none&prefer_cache=true';
const original=globalThis.fetch;
async function scenario(respond,stop){
 const controller=new AbortController();
 let calls=0,active=true;
 globalThis.fetch=async(input,{signal})=>{
  assert.equal(input,url);
  assert.equal(signal,controller.signal);
  return respond(++calls);
 };
 try{
  const result=readBarSnapshot(url,controller.signal,()=>active);
  if(stop)setTimeout(()=>{active=false;if(stop==='abort')controller.abort()},10);
  return {result:await result,calls};
 }finally{globalThis.fetch=original}
}
const fail=()=>{throw new TypeError('Failed to fetch')};
try{
 const recovered=await scenario(n=>n===1?fail():Response.json({adjustment:'none',bars:[]}));
 assert.equal(recovered.calls,2);
 assert.equal(recovered.result.payload.adjustment,'none');
 assert.equal((await scenario(()=>Response.json({detail:'rate limit'},{status:429}))).calls,1);
 let calls=0;
 await assert.rejects(scenario(n=>{calls=n;return fail()}),BarConnectionError);
 assert.equal(calls,2);
 for(const stop of ['abort','superseded']){
  await assert.rejects(scenario(n=>{calls=n;return fail()},stop),TypeError);
  assert.equal(calls,1);
 }
 console.log('Bar snapshot retry, limit, cancellation and supersession passed');
}finally{globalThis.fetch=original}
