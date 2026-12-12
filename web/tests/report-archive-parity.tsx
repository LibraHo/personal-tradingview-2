import {flushSync} from 'react-dom';
import {createRoot} from 'react-dom/client';
import Original from 'frozen-report-archive';
import {waitAnalysis as previousPoll} from 'frozen-analysis-client';
import {waitAnalysis as currentPoll} from '../src/marketAnalysisClient';
import Current from '../src/MarketAnalysis';

const settle=()=>new Promise<void>(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r())));
type RequestLog={url:string;owner:string|null;signal?:AbortSignal|null;reply:(value:unknown,code?:number)=>void};
const chart={symbol:'US.TEST',period:'1d',mode:'regular'} as const;
async function run(Component:typeof Current){
 const pending:RequestLog[]=[],opened:unknown[]=[],states:unknown[]=[];
 localStorage.setItem('market-analysis-archive-key','ab'.repeat(32));
 const originalFetch=window.fetch;
 window.fetch=async(path,init)=>{
  const url=String(path);
  if(!url.includes('/archive'))return Response.json({enabled:false});
  return new Promise(r=>pending.push({url,owner:new Headers(init?.headers).get('X-Analysis-Archive'),signal:init?.signal,
   reply:(value,code=200)=>r(Response.json(value,{status:code}))}));
 };
 const root=createRoot(document.getElementById('panel')!);
 const section=()=>document.querySelector<HTMLElement>('section[aria-label="分析归档"]');
 const button=(label:string,from:ParentNode=document)=>[...from.querySelectorAll('button')].find(b=>b.textContent?.includes(label))!;
 const click=(node:HTMLButtonElement)=>{node.focus();node.click()};
 const row=(id:string,symbol:string,period:string,mode:string)=>({id,symbol,period,mode,completed:'2026-10-12T12:30:00+00:00',started:''});
 const a=row('a/b?#','US.A&A','1d','regular'),b=row('b','SH.测试','120m','all'),c=row('c','US.C','5m','extended');
 async function state(name:string){
  await settle();
  const s=section(),text=(v:Element)=>v.textContent;
  states.push({name,children:s?[...s.children].map(v=>[v.tagName,v.getAttribute('role'),v.className,text(v)]):null,
   rows:s?[...s.querySelectorAll('li')].map(li=>[li.querySelector('strong')?.textContent,
    li.querySelector('time')?.dateTime,li.querySelector('svg')?.getAttribute('aria-hidden')]):[],
   focused:s?.contains(document.activeElement)?document.activeElement?.textContent:null,
   requests:pending.map(v=>[v.url,v.owner,v.signal?.aborted]),opened:[...opened]});
 }
 const last=()=>pending.at(-1)!;
 try{
  flushSync(()=>root.render(<Component chart={chart} onClose={()=>{}} onSettings={()=>{}} onApply={()=>{}}
   busy={false} onStart={()=>{}} opened={null} onOpen={r=>opened.push(r)}/>));
  await settle();click(button('归档'));await state('pending');
  last().reply({detail:'未能读取 <归档>'},503);await state('page error');
  click(button('重试',section()!));await state('retry');
  last().reply({reports:[],next:null});await state('empty');
  click(button('盘面解读'));
  await settle();click(button('归档'));await state('reopen');
  last().reply({reports:[a,b],next:109});await state('first page');
  click(button('更早的分析'));await state('requested page two');
  last().reply({reports:[c],next:51});await state('append');
  click(button('US.A&A'));await state('first selection');
  const superseded=last();
  click(button('SH.测试'));await state('second selection');
  superseded.reply({analysis:'old'});await state('late detail ignored');
  last().reply({detail:'选择失败'},400);await state('detail error');
  click(button('重试'));await state('retry page after detail failure');
  last().reply({reports:[c],next:null});await state('retried cursor');
  click(button('US.A&A'));await state('select report');
  last().reply({analysis:'fixture result',coverage:[]});await state('open detail');
  click(button('归档'));await state('start again');
  const cancelled=last();flushSync(()=>root.unmount());cancelled.reply({reports:[a],next:null});
  await state('unmounted');
 }finally{
  if(document.querySelector('dialog'))flushSync(()=>root.unmount());
  window.fetch=originalFetch;
 }
 return states;
}
async function polling(wait:typeof currentPoll){
 const fetchBefore=window.fetch,timerBefore=window.setTimeout, outcomes:unknown[]=[];
 window.setTimeout=((cb:TimerHandler,ms?:number,...args:unknown[])=>timerBefore(cb,ms===1200?0:ms,...args)) as typeof window.setTimeout;
 try{
  for(const archived of [false,true])for(const script of [
   ['done'],['running','done'],['network','network','done'],['network','network','network','network','done'],
   ['502','503','504','502','done'],['503','network','503','running','503','network','done'],
   ['404','done'],['401'],['opaque'],['failed'],['failed empty'],['aborted'],['close request'],
  ]){
   const controller=new AbortController(),trace:unknown[]=[];
   if(script[0]==='aborted')controller.abort(Error('fixture cancelled'));
   let at=0;
   window.fetch=async(url,init)=>{
    trace.push([String(url),init?.cache,new Headers(init?.headers).get('X-Analysis-Archive')]);
    const step=script[at++];
    if(!step)throw Error('unexpected fixture request');
    if(step==='network')throw Error('fixture disconnect');
    if(step==='close request'){controller.abort();throw Error('request cancelled')}
    if(step==='opaque')return Response.error();
    if(step.startsWith('failed'))return Response.json({state:'failed',message:step==='failed'?'fixture error':''});
    if(Number(step))return Response.json({detail:'HTTP '+step},{status:Number(step)});
    if(String(url).includes('/archive/'))return Response.json({report:'archived'});
    return Response.json({state:step,result:{report:'complete'}});
   };
   let value;
   try{value=['ok',await wait('a /?#',controller.signal,archived)]}catch(e){value=['error',(e as Error).message]}
   outcomes.push([archived,script,trace,value]);
  }
 }finally{window.fetch=fetchBefore;window.setTimeout=timerBefore}
 return outcomes;
}
try{
 const old=await run(Original),current=await run(Current);
 for(let i=0;i<old.length;i++)if(JSON.stringify(old[i])!==JSON.stringify(current[i]))
  throw Error('archive '+JSON.stringify(old[i])+' != '+JSON.stringify(current[i]));
 const before=await polling(previousPoll),after=await polling(currentPoll);
 for(let i=0;i<before.length;i++)if(JSON.stringify(before[i])!==JSON.stringify(after[i]))throw Error('poll '+JSON.stringify(before[i])+' != '+JSON.stringify(after[i]));
 document.body.dataset.result=String(old.length+before.length);
}catch(e){document.body.dataset.error=String(e)}
