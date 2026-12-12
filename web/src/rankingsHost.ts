import {browserInstance} from './browserModel';
import type {RadarItem} from './MarketRadar';

type View={memory:WebAssembly.Memory;rankings_input(len:number):number;rankings_begin(cn:boolean,kind:number):number;
  rankings_action(op:number,index:number):void;rankings_reply(ticket:number,success:boolean):boolean;
  rankings_output(part:number,index:number):number;rankings_size():number};
type Actions={onOpen:(item:RadarItem)=>void;onFavorite:(item:RadarItem)=>void;onMembers:(item:RadarItem)=>void;
  onScan:(name:string,items:RadarItem[])=>void;onKind:()=>void;onBusy:(busy:boolean)=>void};
export const rankingsModel=()=>browserInstance() as unknown as View;

export function mountRankings(root:HTMLElement,core:View,market:string,actions:()=>Actions){
  const encoder=new TextEncoder(),decoder=new TextDecoder();
  function put(text:string){
    const bytes=encoder.encode(text),ptr=core.rankings_input(bytes.length);
    new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
  }
  function out(part:number,index=0){
    const ptr=core.rankings_output(part,index);
    return decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.rankings_size()));
  }
  let ticket=core.rankings_begin(market==='CN',-1);
  root.innerHTML=out(0);
  const query=root.querySelector<HTMLInputElement>('[aria-label="搜索板块"]')!;
  const kind=root.querySelector<HTMLSelectElement>('[data-kind]')!,sort=root.querySelector<HTMLSelectElement>('[data-sort]')!;
  const nodes=[root,root.querySelector('[data-summary]')!,root.querySelector('[data-notices]')!,root.querySelector('.radar-meta')!,
    root.querySelector('tbody')!,root.querySelector('[data-empty]')!];
  const rendered:string[]=[];
  let controller:AbortController|undefined;
  const request=()=>JSON.parse(out(6)) as [string,Record<string,string>|[string,string][]]|null;
  function render(){
    for(let i=1;i<=5;i++){
      const value=out(i);
      if(value===rendered[i])continue;
      rendered[i]=value;
      const node=nodes[i];
      if(i===3){node.textContent=value;continue}
      const focus=document.activeElement instanceof HTMLElement&&node.contains(document.activeElement)?document.activeElement:null;
      const key=focus?.getAttributeNames().find(k=>k.startsWith('data-'));
      const symbol=focus?.closest('tr')?.querySelector('small')?.textContent;
      node.innerHTML=value;
      if(key){
        const scope=symbol?[...node.querySelectorAll('tr')].find(row=>row.querySelector('small')?.textContent===symbol):node;
        scope?.querySelector<HTMLElement>('['+key+']')?.focus({preventScroll:true});
      }
    }
  }
  async function load(id:number){
    controller?.abort();
    const active=controller=new AbortController();
    actions().onBusy(true);render();
    let deadline:ReturnType<typeof setTimeout>|undefined;
    try{
      let next=request();
      while(next){
        const [path,args]=next;
        deadline=setTimeout(()=>active.abort(),30000);
        const res=await fetch('/api/'+path+'?'+new URLSearchParams(args),{signal:active.signal});
        const data=await res.json();
        clearTimeout(deadline);
        if(controller!==active)return;
        if(active.signal.aborted)throw Error('板块行情读取超时');
        if(!res.ok)throw Error(data.detail||'数据请求失败');
        const stamp=path==='quotes'?Date.now():data.updated&&1000*data.updated;
        put(JSON.stringify({data,updated:stamp?new Date(stamp).toLocaleString():''}));
        if(!core.rankings_reply(id,true))return;
        render();next=request();
      }
    }catch(error){
      if(controller!==active)return;
      put(active.signal.aborted?'板块行情读取超时':error instanceof Error?error.message:String(error));
      core.rankings_reply(id,false);render();
    }finally{
      clearTimeout(deadline);
      if(controller===active){controller=undefined;actions().onBusy(false)}
    }
  }
  const update=(op:number,index=0)=>{core.rankings_action(op,index);render()};
  query.oninput=()=>{put(query.value);update(0)};
  sort.onchange=()=>update(1,sort.selectedIndex);
  kind.onchange=()=>{actions().onKind();ticket=core.rankings_begin(market==='CN',kind.selectedIndex);void load(ticket)};
  root.onchange=event=>{
    const box=event.target;
    if(box instanceof HTMLInputElement&&box.hasAttribute('data-pick'))update(box.checked?2:3,Number(box.closest('tr')?.dataset.index));
  };
  root.onclick=event=>{
    const button=event.target instanceof Element?event.target.closest('button'):null;
    if(!button)return;
    if(button.hasAttribute('data-all'))return update(4);
    if(button.hasAttribute('data-clear'))return update(5);
    const {onOpen,onFavorite,onScan,onMembers}=actions();
    if(button.hasAttribute('data-scan')){const [name,items]=JSON.parse(out(8));onScan(name,items);return}
    const row=button.closest('tr');
    if(!row)return;
    const item:RadarItem=JSON.parse(out(7,Number(row.dataset.index)));
    if(button.hasAttribute('data-open'))onOpen(item);
    if(button.hasAttribute('data-favorite'))onFavorite(item);
    if(button.hasAttribute('data-single'))onScan(item.name,[item]);
    if(button.hasAttribute('data-members'))onMembers(item);
    if(button.hasAttribute('data-leader')&&item.leader)onOpen({symbol:item.leader,name:item.leader});
  };
  return {load:()=>{ticket=core.rankings_begin(market==='CN',-1);void load(ticket)},
    favorites:(symbols:string[])=>{put(JSON.stringify(symbols));update(6)},
    dispose(){controller?.abort();controller=undefined;root.onclick=null;root.onchange=null;kind.onchange=null;sort.onchange=null;query.oninput=null}};
}
