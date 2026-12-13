import {browserInstance} from './browserModel';
import {mountDrawingAccess} from './drawingAccess';

type CacheView={
  memory:WebAssembly.Memory;
  cache_input(len:number):number;
  cache_field(i:number):void;
  cache_shell(embedded:boolean):void;
  cache_keyboard(embedded:boolean,escape:boolean,tab:boolean,shift:boolean,first:boolean,last:boolean):number;
  cache_request():number;
  cache_accept(ticket:number):boolean;
  cache_result(success:boolean,hasData:boolean):void;
  cache_show_data():boolean;
  cache_pending():void;
  cache_summary():void;
  cache_row():void;
  cache_end(empty:boolean):void;
  cache_html():number;
  cache_html_len():number;
};
type Coverage={period:string;mode:string;count:number;oldest:number;newest:number};
type Status={total_bars:number;bytes:number;intraday_retention_days:number;daily_retention_days:number;
  long_retention_days?:number;series:Coverage[]};

export function mountCachePanel(root:HTMLDivElement,embedded:boolean,close:()=>void){
  const wasm=browserInstance() as unknown as CacheView;
  const decoder=new TextDecoder(),encoder=new TextEncoder();
  const html=()=>decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.cache_html(),wasm.cache_html_len()));
  function fields(...values:unknown[]){
    values.forEach((value,i)=>{
      const bytes=encoder.encode(value==null?'':String(value)),ptr=wasm.cache_input(bytes.length);
      new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
      wasm.cache_field(i);
    });
  }
  wasm.cache_shell(embedded);
  root.innerHTML=html();
  const box=root.querySelector<HTMLElement>('.cache-dialog')!;
  const section=box.querySelector('section')!;
  section.hidden=embedded;
  const disposeAccess=embedded?()=>{}:mountDrawingAccess(section);
  const button=box.querySelector<HTMLButtonElement>('.cache-title button');
  if(button)button.onclick=close;
  box.onkeydown=e=>{
    const nodes=box.querySelectorAll<HTMLElement>('button,a[href],input,select');
    const first=nodes[0],last=nodes[nodes.length-1];
    const action=wasm.cache_keyboard(embedded,e.key==='Escape',e.key==='Tab',e.shiftKey,
      !!first&&document.activeElement===first,!!last&&document.activeElement===last);
    if(action===1)close();
    if(action===2||action===3){e.preventDefault();(action===2?last:first).focus()}
  };
  let data:Status|null=null;
  function render(symbol?:string){
    if(data&&wasm.cache_show_data()){
      fields(Number(data.total_bars).toLocaleString(),(data.bytes/1024/1024).toFixed(1),
        data.intraday_retention_days,data.daily_retention_days,data.long_retention_days||3650,symbol);
      wasm.cache_summary();
      const date=(n:number)=>new Date(n*1000).toLocaleDateString('zh-CN',{
        timeZone:symbol?.startsWith('US.')?'America/New_York':'Asia/Shanghai'});
      for(const row of data.series){
        fields(row.period,row.mode,row.count,date(row.oldest),date(row.newest));wasm.cache_row();
      }
      wasm.cache_end(!data.series.length);
    }else wasm.cache_pending();
    while(section.nextSibling)section.nextSibling.remove();
    section.insertAdjacentHTML('afterend',html());
  }
  function load(symbol?:string){
    const ticket=wasm.cache_request();
    const before=document.activeElement as HTMLElement|null;
    if(!embedded)box.querySelector('button')?.focus();
    render(symbol);
    fetch('/api/cache/status'+(symbol?'?symbol='+encodeURIComponent(symbol):'')).then(async response=>{
      if(!response.ok)throw Error('缓存信息暂不可用');
      return response.json();
    }).then(value=>{
      if(!wasm.cache_accept(ticket))return;
      data=value;wasm.cache_result(true,!!value);render(symbol);
    }).catch(error=>{
      if(!wasm.cache_accept(ticket))return;
      fields(error.message);wasm.cache_result(false,false);render(symbol);
    });
    return ()=>{wasm.cache_request();if(!embedded)before?.focus()};
  }
  return {load,dispose(){wasm.cache_request();disposeAccess();root.replaceChildren()}};
}
