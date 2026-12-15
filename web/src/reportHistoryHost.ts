import {browserInstance} from './browserModel';
import {readArchive} from './marketAnalysisClient';
import {periodNames,type PlanPeriod} from './tradeBookClient';
import type {AnalysisChart} from './MarketAnalysis';
import type {OpenReport,Report} from './useBackgroundReport';

const kinds:Record<string,string>={ai_trend:'AI 趋势线',strokes:'缠论画线',chan:'缠论解读',patterns:'形态画线',levels:'支撑压力',range:'震荡带',fibonacci:'斐波那契'};
type Row=AnalysisChart & {id:string;completed:string};
type Kernel={
 memory:WebAssembly.Memory;archive_input(n:number):number;archive_begin(older:boolean):boolean;archive_cursor():number;
 archive_page():number;archive_error(page:boolean):void;archive_selection(index:number):number;archive_rows(start:number):number;
 archive_footer():number;archive_output_len():number;
};

export function mountReportHistory(root:HTMLElement,onOpen:(item:OpenReport)=>void,symbol?:string){
 const wasm=browserInstance() as unknown as Kernel,encoder=new TextEncoder(),decoder=new TextDecoder();
 const lifetime=new AbortController();
 let page:AbortController|undefined,selection:AbortController|undefined,list:HTMLUListElement|undefined;
 let footerText:string|undefined;
 const heading=document.createElement('h3');heading.textContent=symbol?symbol+' · 全部周期':'全部股票 · 所有周期';root.replaceChildren(heading);
 let filter=()=>{};
 if(!symbol){
  const bar=document.createElement('div');
  bar.className='archive-filters';
  const search=document.createElement('input');
  search.type='search';search.placeholder='搜索已加载的股票代码、周期或类型';
  search.setAttribute('aria-label',search.placeholder);
  const count=document.createElement('small');count.setAttribute('role','status');
  bar.append(heading,search,count);root.replaceChildren(bar);
  filter=()=>{
   const query=search.value.trim().toLowerCase();
   const rows=list?.querySelectorAll('li')??[];
   let matches=0;
   for(const row of rows){
    row.hidden=!(row.textContent||'').toLowerCase().includes(query);
    if(!row.hidden)matches++;
   }
   count.textContent=query?'匹配 '+matches+' / '+rows.length+' 条':'已加载 '+rows.length+' 条';
  };
  search.addEventListener('input',filter,{signal:lifetime.signal});
 }
 const anchorTitle=heading.parentElement===root?heading:heading.parentElement!;
 function input(s:string){
  const bytes=encoder.encode(s),p=wasm.archive_input(bytes.length);
  new Uint8Array(wasm.memory.buffer,p,bytes.length).set(bytes);
 }
 function text(p:number){return decoder.decode(new Uint8Array(wasm.memory.buffer,p,wasm.archive_output_len()))}
 function footer(){
  const html=text(wasm.archive_footer());
  if(html===footerText)return;
  footerText=html;
  const anchor=list??anchorTitle;
  while(anchor.nextSibling)anchor.nextSibling.remove();
  anchor.insertAdjacentHTML('afterend',html);
 }
 function fail(error:unknown,isPage:boolean){input((error as Error).message??'');wasm.archive_error(isPage);footer()}
 async function load(older:boolean){
  if(!wasm.archive_begin(older))return;
  page?.abort();
  const controller=new AbortController();page=controller;
  const cursor=wasm.archive_cursor();
  footer();
  try{
   const result=await readArchive<{reports:Row[];next:number|null}>(cursor?'?before='+cursor:'',controller.signal);
   if(controller.signal.aborted)return;
   input(JSON.stringify({symbol,next:result.next,reports:result.reports.map(row=>({...row,
    period_label:(periodNames[row.period as PlanPeriod]??'')+' · '+(row.id.startsWith('draw-')?kinds[row.id.split('-')[1]]??'画线':'盘面解读'),display_time:new Date(row.completed).toLocaleString('zh-CN',{hour12:false})}))}));
   const start=wasm.archive_page();
   if(start<0)throw Error('未收到分析服务的有效响应，请重试。');
   const html=text(wasm.archive_rows(start));
   if(!cursor&&list){list.remove();list=undefined}
   // The server pages across all symbols. Skip empty pages until the first match.
   if(!html&&symbol&&result.next&&(!cursor||result.next<cursor)){
    void load(true);
    return;
   }
   if(html){
    if(!list){list=document.createElement('ul');list.className='report-archive';anchorTitle.after(list)}
    list.insertAdjacentHTML('beforeend',html);
   }
   filter();footer();
  }catch(error){if(!controller.signal.aborted)fail(error,true)}
 }
 async function open(index:number){
  selection?.abort();
  const controller=new AbortController();selection=controller;
  const data=text(wasm.archive_selection(index));footer();
  if(!data)return;
  const {id,chart}=JSON.parse(data) as {id:string;chart:AnalysisChart};
  try{
   const result=await readArchive<Report>('/'+encodeURIComponent(id),controller.signal);
   if(!controller.signal.aborted&&(!symbol||symbol===chart.symbol)){
    onOpen({chart:{...chart,adjustment:result.adjustment==='none'?'none':undefined},result});
   }
  }catch(error){if(!controller.signal.aborted)fail(error,false)}
 }
 root.addEventListener('click',event=>{
  const button=(event.target as Element).closest('button');
  if(!button)return;
  if(button.hasAttribute('data-row'))void open(Number(button.dataset.row));
  else if(button.hasAttribute('data-retry'))void load(false);
  else if(button.hasAttribute('data-older'))void load(true);
 },{signal:lifetime.signal});
 void load(false);
 return ()=>{lifetime.abort();page?.abort();selection?.abort()};
}
