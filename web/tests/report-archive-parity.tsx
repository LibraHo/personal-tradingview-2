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
  const s=section(),text=(v:Element)=>label(v.textContent);
  // V2 distinguishes regular reports from drawings in the combined archive.
  // Apply the expected label only to the frozen plain-report rows.
  const label=(value:string|null|undefined)=>Component===Original?
    value?.replace(/(US\.A&A · 日线|SH\.测试 · 2 小时|US\.C · 5 分钟)/g,'$1 · 盘面解读'):value;
  states.push({name,children:s?[...s.children].map(v=>[v.tagName,v.getAttribute('role'),v.className,text(v)]):null,
   rows:s?[...s.querySelectorAll('li')].map(li=>[label(li.querySelector('strong')?.textContent),
    li.querySelector('time')?.dateTime,li.querySelector('svg')?.getAttribute('aria-hidden')]):[],
   focused:s?.contains(document.activeElement)?label(document.activeElement?.textContent):null,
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
async function formReplay(Component:typeof Current){
 const root=createRoot(document.getElementById('panel')!);
 const requests:{url:string;signal?:AbortSignal|null;reply:(data:unknown,status?:number)=>void}[]=[];
 const starts:unknown[]=[],states:unknown[]=[],before=window.fetch;
 let checks=0,polls=0;
 window.fetch=async(url,init)=>{
  if(Component===Current&&String(url).endsWith('/jobs')){
   const body=JSON.parse(String(init?.body));
   if(!body.preflight||init?.method!=='POST')throw Error('expected sample check');
   return Response.json({id:'sample-'+(++checks)});
  }
  if(Component===Current&&String(url).endsWith('/jobs/sample-'+checks)){
   polls++;
   return Response.json({state:'done',result:{issues:[],counts:{},higher:null}});
  }
  return new Promise(resolve=>requests.push({url:String(url),signal:init?.signal,reply:(data,status=200)=>resolve(Response.json(data,{status}))}));
 };
 const options={enabled:true,higher:['5m','15m','60m','120m'],defaults:['15m','60m'],indicators:{Z:'价差 <Z>',A:'换手 & 流量'}};
 let props:Parameters<typeof Current>[0]={chart,busy:false,opened:null,onMode(){},onOpen(){},onClose(){},onSettings(){},onApply(){},onStart:(refs,indicators,expanded)=>starts.push([refs,indicators,Component===Original?false:expanded])};
 function render(patch:Partial<typeof props>={}){
  props={...props,...patch};flushSync(()=>root.render(<Component {...props}/>));
 }
 const card=()=>Array.from(document.querySelectorAll<HTMLElement>('.analysis-card')).find(el=>el.querySelector('.analysis-actions') && !el.closest('[hidden]'));
 const choices=()=>Array.from(card()?.querySelectorAll<HTMLInputElement>('fieldset.analysis-choices input')??[]);
 const button=(word:string)=>Array.from(document.querySelectorAll('button')).find(b=>b.textContent?.trim()===word)!;
 async function state(name:string){
  await settle();
  if(Component===Current&&(name==='start with selection'||name==='retained indicators')){
   for(let i=0;i<100&&starts.length<checks;i++)await new Promise(r=>setTimeout(r,25));
   if(!checks||starts.length!==checks||polls!==checks)throw Error('missing sample check');
   await settle();
  }
  const result=document.querySelector<HTMLElement>('section[aria-label="分析结果"]');
  const text=(el:Element|null)=>el?.textContent?.replace(/\s+/g,' ').trim()??null;
  states.push([name,choices().map(el=>[text(el.parentElement),el.checked,el.disabled,el.matches(':disabled')]),
    text(card()?.querySelector('.analysis-actions')?.previousElementSibling??null),text(card()?.querySelector('.analysis-run')??null),
    Boolean(card()?.querySelector<HTMLButtonElement>('.analysis-run')?.disabled),text(document.querySelector('[role=alert]')),
    text(result),result?.querySelector('details')?.open??null,result?.querySelectorAll('li').length??null,
    document.activeElement?.tagName==='INPUT'?choices().indexOf(document.activeElement as HTMLInputElement):null,
    [...starts],requests.map(r=>[r.url,r.signal?.aborted])]);
 }
 try{
  render();await state('read options');requests.at(-1)!.reply({detail:'bad'},503);await state('initial error');
  button('重试').click();await state('retrying');requests.at(-1)!.reply(options);await state('default selections');
  for(const i of [3,0,1,0,5,4,5]){
   const el=choices()[i];el.focus();el.click();await state('toggle '+i);
  }
  const start=card()!.querySelector<HTMLButtonElement>('.analysis-run')!;
  start.focus();start.click();await state('start with selection');
  render({busy:true});await state('running');render({busy:false});await state('idle');
  button('AI 画线').click();await state('drawings');button('盘面解读').click();await state('back to selection');
  const result={analysis:'测试 <img src=x> & 多行\n行情',started:'2026-04-15T00:11:00Z',completed:'2026-04-15T00:12:00Z',
    indicators:['A','Z','unknown'],coverage:[{period:'5m',mode:'extended',count:13,stale:true,last:1776210600,issue:'延迟 <x>'},
    {period:'1d',mode:'regular',count:0,stale:false,last:null,issue:null}]} as const;
  render({opened:{chart,result:JSON.parse(JSON.stringify(result))}});await state('report');
  document.querySelector<HTMLDetailsElement>('.analysis-samples')!.open=true;
  render({busy:true});await state('expanded during rerender');
  const cn={...chart,symbol:'SH.600000'};
  if(Component===Current){
   // Changing the active chart must not relabel an archived US report.
   render({chart:cn});await settle();
   const sample=document.querySelector('.analysis-samples')?.textContent;
   if(!sample?.includes('美东时间')||!sample.includes('19:50'))throw Error('archive time zone changed');
  }
  render({chart:cn,opened:{chart:cn,result:JSON.parse(JSON.stringify(result))}});
  await state('switch market and time zone');
  requests.at(-1)!.reply({...options,defaults:[],higher:[],indicators:{A:'新名称'}});await state('new defaults and labels');
  render({busy:false});card()?.querySelector<HTMLButtonElement>('.analysis-run')!.click();await state('retained indicators');
  if(Component===Current&&(checks!==2||polls!==2))throw Error('expected two preflights');
 }finally{flushSync(()=>root.unmount());window.fetch=before}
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
 const a=await formReplay(Original),b=await formReplay(Current);
 for(let i=0;i<a.length;i++)if(JSON.stringify(a[i])!==JSON.stringify(b[i]))throw Error('form '+JSON.stringify(a[i])+' != '+JSON.stringify(b[i]));
 document.body.dataset.result=String(old.length+before.length+a.length);
}catch(e){document.body.dataset.error=String(e)}
