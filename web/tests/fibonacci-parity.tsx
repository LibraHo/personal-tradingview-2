import {flushSync} from 'react-dom';
import {createRoot} from 'react-dom/client';
import * as original from 'frozen-fibonacci';
import * as current from '../src/FibonacciLevels';
import type {PlanPeriod} from '../src/tradeBookClient';

const settle=()=>new Promise<void>(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r())));
const wave={points:[{price:1200.0123456789,time:1793511000},{price:1100.55,time:1793532600}],
 levels:[{ratio:0,price:100},{ratio:.618,price:.0000123456},{ratio:1,price:789123}],
 extensions:[{ratio:1.618,price:10012.5}],extend_by_default:false};
async function replay(module:typeof current){
 const {PlanFibonacci,FibonacciLevels}=module;
 const main=document.querySelector('main')!,root=createRoot(main);
 const requests:{url:string;signal?:AbortSignal|null;cache?:RequestCache;answer:(v:unknown,status?:number)=>void}[]=[];
 const receipts:unknown[]=[],states:unknown[]=[];
 const actions={onDefense:(price:number,label:string)=>receipts.push(['defense',price,label]),onTarget:(p:number)=>receipts.push(['target',p])};
 const save=window.fetch;
 window.fetch=(url,init)=>new Promise(r=>requests.push({url:String(url),signal:init?.signal,cache:init?.cache,
  answer:(v,status=200)=>r(Response.json(v,{status}))}));
 let symbol='',period:PlanPeriod='1d',mode='regular',refresh=0;
 const render=()=>flushSync(()=>root.render(<PlanFibonacci {...{symbol,period,mode,refresh,actions}}/>));
 const details=()=>main.querySelector('details')!;
 const select=()=>main.querySelector('select')!;
 const last=()=>requests.at(-1)!;
 async function state(name:string){
  await settle();
  const nodes=[...main.querySelectorAll('summary,p,select,option,.plan-reference-row,button')];
  states.push({name,open:main.querySelector('details')?.open,nodes:nodes.map(n=>[n.tagName,n.className,n.getAttribute('role'),n.textContent,(n as HTMLSelectElement).value]),
   focused:main.contains(document.activeElement)?[document.activeElement?.tagName,document.activeElement?.textContent,document.activeElement?.closest('.plan-reference-row')?.querySelector('strong')?.textContent]:null,
   requests:requests.map(v=>[v.url,v.cache,v.signal?.aborted]),receipts:[...receipts]});
 }
 function setMode(value:string){select().focus();select().value=value;select().dispatchEvent(new Event('change',{bubbles:true}))}
 function click(index:number){const b=main.querySelectorAll('button')[index];b.focus();b.click()}
 try{
  render();await state('missing');details().open=true;await state('open without symbol');
  symbol='US.SPY';render();await state('loading');
  last().answer({fibonacci:wave,stale:true});await state('cached wave');
  setMode('always');await state('extensions on');click(6);click(7);await state('extension actions');
  setMode('off');await state('extensions off');setMode('auto');await state('auto');
  details().open=false;await state('closed retains wave');
  details().open=true;await state('reload visible value');
  const delayed=last();symbol='SH.600000';period='240m';mode='extended';render();await state('switch market while loading');
  delayed.answer({fibonacci:wave});await state('discard previous reply');
  last().answer({fibonacci:{...wave,points:[...wave.points].reverse(),extend_by_default:true}});await state('extended by default');
  click(0);click(3);await state('retracement actions');
  refresh++;render();await state('refresh');
  last().answer({message:'bad'},503);await state('HTTP error');
  refresh++;render();await settle();last().answer({stale:true,fibonacci:null});await state('cached empty');
  refresh++;render();await settle();const closing=last();details().open=false;await state('close cancels');
  closing.answer({fibonacci:wave});await state('stale close reply');
  details().open=true;await settle();const pending=last();
  for(const withActions of [false,true]){
   flushSync(()=>root.render(<FibonacciLevels value={wave as current.Retracement} symbol={withActions?'US.SPY':''} period="1w" actions={withActions?actions:undefined}/>));
   await state('standalone '+withActions);
   if(withActions){
    click(1);click(4);await state('standalone actions');
    const reordered={...wave,levels:[...wave.levels].reverse()} as current.Retracement;
    flushSync(()=>root.render(<FibonacciLevels value={reordered} symbol="US.SPY" period="1w" actions={actions}/>));
    await state('focused ratio after reordering');
    flushSync(()=>root.render(<FibonacciLevels value={{...reordered,levels:wave.levels.slice(0,1)}} symbol="US.SPY" period="1w" actions={actions}/>));
    await state('focused ratio removed');
   }
  }
  pending.answer({});await state('late reply after unmount');
 }finally{flushSync(()=>root.unmount());window.fetch=save}
 return states;
}
try{
 const a=await replay(original),b=await replay(current);
 for(let i=0;i<a.length;i++)if(JSON.stringify(a[i])!==JSON.stringify(b[i]))throw Error(JSON.stringify({expected:a[i],actual:b[i]}));
 document.body.dataset.result=String(a.length);
}catch(error){document.body.dataset.error=String(error)}
