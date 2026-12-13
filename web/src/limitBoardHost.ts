import {browserInstance} from './browserModel';
import type {Stock} from './limitBoardStock';

type Snapshot = {
  trade_date:string; dates:string[]; sealed:Stock[]; broken:Stock[];
  source:string; updated:number; stale:boolean; error?:string;
};
type BoardView = {
  memory:WebAssembly.Memory;
  board_input(length:number):number;
  board_begin(clear:boolean):number;
  board_reply(ticket:number,success:boolean):boolean;
  board_action(action:number,value:number):void;
  board_state():number;
  board_render(part:number):number;
  board_len():number;
};

const statuses = ['封板','回封','首封未开','炸板'];
const collator = new Intl.Collator('zh-CN',{numeric:true});
const amount = new Intl.NumberFormat('zh-CN',{maximumFractionDigits:1});
function funds(n:number|null){
  if(n==null)return '—';
  return n>=1e8?(n/1e8).toFixed(2)+' 亿':amount.format(n/1e4)+' 万';
}
function percent(n:number|null|undefined,signed=false){
  return n==null?'—':(signed&&n>0?'+':'')+n.toFixed(2)+'%';
}

// Supply the browser's locale ordering and decimal display to the Rust table.
export function snapshotInput(data:Snapshot){
  const strings = new Set(statuses);
  for(const pool of [data.sealed,data.broken])for(const s of pool){
    strings.add(s.name||s.symbol);
    strings.add(s.symbol);
    if(s.industry?.trim())strings.add(s.industry.trim());
  }
  const sorted = [...strings].sort(collator.compare);
  const ranks = new Map<string,number>();
  let rank=0;
  sorted.forEach((value,i)=>{
    if(i>0&&collator.compare(sorted[i-1],value)!==0)rank++;
    ranks.set(value,rank);
  });
  function stock(s:Stock){
    return {
      name:s.name||s.symbol,symbol:s.symbol,industry:s.industry||'—',
      search:[s.name,s.symbol,s.industry].map(v=>v?.toLowerCase()||''),
      rank:[ranks.get(s.name||s.symbol),ranks.get(s.industry?.trim()||''),ranks.get(s.symbol)],
      numeric:[s.streak,s.price,s.change,s.first_seal,s.last_seal,s.reopen_count,s.sealed_funds,
        s.turnover_amount,s.seal_to_turnover_pct,s.seal_to_float_pct,s.turnover_pct],
      display:[s.streak==null?'—':s.streak+' 板',s.price?.toFixed(2)??'—',percent(s.change,true),'','',
        String(s.reopen_count??'—'),funds(s.sealed_funds),funds(s.turnover_amount),
        percent(s.seal_to_turnover_pct),percent(s.seal_to_float_pct),percent(s.turnover_pct)]
    };
  }
  const total=data.sealed.length+data.broken.length;
  return JSON.stringify({sealed:data.sealed.map(stock),broken:data.broken.map(stock),dates:data.dates,
    source:data.source||'',date:data.trade_date,updated:new Date(data.updated*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false}),
    stale:!!data.stale,error:data.error||'',rate:total?(100*data.sealed.length/total).toFixed(1)+'%':'—',status:statuses.map(s=>ranks.get(s))});
}

export function mountLimitBoard(root:HTMLElement,onOpen:(stock:Stock)=>void,onPlan:(stock:Stock)=>void,onAvailability?:(enabled:boolean)=>void){
  const wasm=browserInstance() as unknown as BoardView;
  const encoder=new TextEncoder(),decoder=new TextDecoder();
  function input(value:string){
    const bytes=encoder.encode(value),ptr=wasm.board_input(bytes.length);
    new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
  }
  function html(part:number){
    const ptr=wasm.board_render(part);
    return decoder.decode(new Uint8Array(wasm.memory.buffer,ptr,wasm.board_len()));
  }
  root.innerHTML=html(0);
  const content=root.querySelector<HTMLElement>('[data-content]')!;
  const requests=root.querySelector<HTMLElement>('[data-requests]')!;
  const dates=root.querySelector<HTMLSelectElement>('.lb-heading select')!;
  const height=content.querySelector('select')!,query=content.querySelector('input')!;
  const nodes=[root,dates,requests,content.querySelector('thead tr')!,content.querySelector('.lb-groups')!,
    content.querySelector('[data-metrics]')!,content.querySelector('tbody')!,content.querySelector('[data-footer]')!,root.querySelector('[data-source]')!];
  const rendered:string[]=[];
  let day='',data:Snapshot|null=null,controller:AbortController|undefined;
  function update(part:number){
    const node=nodes[part];
    const value=html(part)||(part===8?'涨停池、炸板池':'');
    if(rendered[part]===value)return;
    rendered[part]=value;
    if(part>=7){node.textContent=value;return}
    const focused=document.activeElement;
    const key=focused instanceof HTMLElement&&node.contains(focused)
      ?['data-sort','data-group','data-open','data-plan'].find(key=>focused.hasAttribute(key)):undefined;
    const rowSymbol=key==='data-open'||key==='data-plan'?focused?.closest('tr')?.querySelector('small')?.textContent:null;
    const id=key?focused?.getAttribute(key):null;
    node.innerHTML=value;
    if(rowSymbol){
      const row=[...node.querySelectorAll('tr')].find(tr=>tr.querySelector('small')?.textContent===rowSymbol);
      row?.querySelector<HTMLElement>('['+key+']')?.focus({preventScroll:true});
    }else if(key&&id!=null)node.querySelector<HTMLElement>('['+key+'="'+id+'"]')?.focus({preventScroll:true});
  }
  function render(){
    const state=wasm.board_state();
    update(1);dates.value=day;update(2);update(8);
    if(!(state&1)){content.remove();return}
    if(!content.parentNode)requests.after(content);
    if((state>>1)===3)height.remove();
    else if(!height.parentNode)query.before(height);
    for(let part=3;part<=7;part++)update(part);
  }
  async function load(clear:boolean){
    controller?.abort();
    const active=controller=new AbortController();
    const ticket=wasm.board_begin(clear);
    if(clear)data=null;
    render();
    try{
      const res=await fetch('/api/radar/limit-up'+(day?'?day='+encodeURIComponent(day):''),{signal:active.signal,cache:'no-store'});
      const value=await res.json();
      if(active.signal.aborted)return;
      if(res.status===503&&String(value.detail).includes('disabled')&&onAvailability){
        onAvailability(false);
        return;
      }
      if(!res.ok)throw Error(value.detail||'读取打板行情失败');
      onAvailability?.(true);
      input(snapshotInput(value));
      if(!wasm.board_reply(ticket,true))throw Error('读取打板行情失败');
      data=value;
    }catch(error){
      if(active.signal.aborted)return;
      input(error instanceof Error?error.message:String(error));wasm.board_reply(ticket,false);
    }
    render();
  }
  const apply=(op:number,value:number)=>{wasm.board_action(op,value);render()};
  dates.onchange=()=>{day=dates.value;void load(true)};
  height.onchange=()=>apply(1,height.selectedIndex);
  query.oninput=()=>{input(query.value.trim().toLowerCase());apply(3,0)};
  function click(event:MouseEvent){
    const button=event.target instanceof Element?event.target.closest('button'):null;
    if(!button||!content.contains(button))return;
    const {sort,group,open,plan}=button.dataset;
    if(sort!==undefined)return apply(2,Number(sort));
    if(group!==undefined)return apply(0,Number(group));
    if(data&&(open!==undefined||plan!==undefined)){
      const pool=(wasm.board_state()>>1)===3?data.broken:data.sealed;
      const stock=pool[Number(open??plan)];
      if(open!==undefined)onOpen({...stock,name:stock.name||stock.symbol});
      else onPlan(stock);
    }
  }
  root.addEventListener('click',click);
  return {refresh:()=>void load(false),dispose(){
    controller?.abort();root.removeEventListener('click',click);
    dates.onchange=null;height.onchange=null;query.oninput=null;
  }};
}
