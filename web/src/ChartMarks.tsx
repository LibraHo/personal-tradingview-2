import {useEffect,useState,useSyncExternalStore} from 'react';
import type {ISeriesPrimitive,Time,UTCTimestamp,SeriesAttachedParameter} from 'lightweight-charts';
import type {Bar} from './indicators';
import {ledgerRequest,localStamp,type BookPage} from './tradeBookClient';
import {workspaceView} from './workspaceModel';

const defaults={fills:false,options:false,chan:false,days:true};
type Option=keyof typeof defaults;
const change='nas-market-chart-marks';
function listen(update:()=>void){
 window.addEventListener(change,update);window.addEventListener('storage',update);
 return ()=>{window.removeEventListener(change,update);window.removeEventListener('storage',update)};
}
export function useMark(key:Option){
 const storage='chart-marks-'+key;
 return [useSyncExternalStore(listen,()=>{
  try{return (localStorage.getItem(storage)??String(defaults[key]))==='true'}catch{return defaults[key]}
 }), (value:boolean)=>{localStorage.setItem(storage,String(value));window.dispatchEvent(new Event(change))}] as const;
}
function Setting({option,label}:{option:Option;label:string}){
 const [on,set]=useMark(option);
 return <label><input type="checkbox" checked={on} onChange={e=>set(e.target.checked)}/>{label}</label>;
}
export function MarkSettings(){
 return <fieldset className="chart-mark-settings"><legend>图表标注</legend>
  <Setting option="fills" label="实际买卖点 · 交易档案中的正股和 ETF 成交"/>
  <Setting option="options" label="正股图显示期权成交 · 看涨 / 看跌"/>
  <Setting option="chan" label="缠论结构 · 自动显示笔、中枢与背驰"/>
  <Setting option="days" label="A 股分钟图和美股 5 分钟 · 日界实线、每两小时虚线"/>
 </fieldset>
}
export function quoteDigits(symbol:string){
 return workspaceView<number>('market_v2',{op:'quote_digits',symbol});
}
export type Execution=[number,string,string,number,number,string,({code:string;right:"C"|"P"})?];
export type TradePoint=[number,'B'|'S'|'T',number[]];
export function useExecutions(symbol:string,enabled:boolean,options=false,stocks=true){
 const [saved,set]=useState<{symbol:string;options:boolean;stocks:boolean;rows:Execution[];error?:string}>();
 useEffect(()=>{
  if(!enabled)return;
  const controller=new AbortController();
  const market=symbol.startsWith('US.')?'US':'CN';
  let busy=false;
  async function read(){
   if(busy||document.hidden)return;
   busy=true;
   try{
    const rows:Execution[]=[];
    let offset=0;
    for(;;){
     const page:BookPage=await ledgerRequest(market,'book?symbol='+encodeURIComponent(symbol)+'&limit=100&offset='+offset,'GET',undefined,controller.signal);
     for(const f of page.fills){
      if(f.symbol!==symbol)continue;
      const contract=f.kind==='option'&&options&&f.right?{code:f.code,right:f.right}:undefined;
      if(f.kind==='stock'?!stocks:!contract)continue;
      const at=new Date(f.at);
      if(Number.isFinite(at.getTime()))rows.push([Math.ceil(at.getTime()/1000),f.side,localStamp(market,at).slice(0,10),f.qty,f.price,localStamp(market,at).slice(11),contract]);
     }
     if(page.fills.length<100||page.next_offset==null)break;
     if(page.next_offset<=offset)throw Error();
     offset=page.next_offset;
    }
    if(!controller.signal.aborted)set({symbol,options,stocks,rows});
   }catch{if(!controller.signal.aborted)set({symbol,options,stocks,rows:[],error:'成交标注读取失败'})}
   finally{busy=false}
  }
  void read();const timer=setInterval(read,60000);window.addEventListener('focus',read);
  return ()=>{clearInterval(timer);controller.abort();window.removeEventListener('focus',read)};
 },[enabled,symbol,options,stocks]);
 return enabled&&saved?.symbol===symbol&&saved.options===options&&saved.stocks===stocks?saved:undefined;
}
export function chartMarks(bars:Bar[],step:number,fills:Execution[]=[],us=false){
 const clock=us?new Intl.DateTimeFormat('en-GB',{timeZone:'America/New_York',hourCycle:'h23',hour:'2-digit',minute:'2-digit'}):null;
 const minutes=(t:number)=>{if(!clock)return null;const [h,m]=clock.format(t*1000).split(':');return Number(h)*60+Number(m)};
 return workspaceView<{groups:TradePoint[];separators:[number,boolean][]}>('market_v2',{
  op:'annotations',step,fills,us,bars:bars.map(b=>[b.time,b.trade_date,b.bar_label,minutes(b.time)])
 });
}
export function dayDividers(bars:Bar[],separators:[number,boolean][],light:boolean):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'bottom' as const,renderer:()=>({draw(target:any){
  if(!host)return;
  const scale=host.chart.timeScale();
  target.useMediaCoordinateSpace(({context:c,mediaSize:{height,width}}:{context:CanvasRenderingContext2D;mediaSize:{height:number;width:number}})=>{
   c.save();
   for(const [i,day] of separators){
    const a=scale.timeToCoordinate(bars[i-1].time as UTCTimestamp),b=scale.timeToCoordinate(bars[i].time as UTCTimestamp);
    if(a==null||b==null||a>width||b<0)continue;
    const x=Math.floor((a+b)/2)+.5;
    c.lineWidth=1;
    c.strokeStyle=light?'#607fa7':'#95aecb';c.globalAlpha=day?.36:.24;
    c.setLineDash(day?[]:[3,5]);c.beginPath();c.moveTo(x,0);c.lineTo(x,height);c.stroke();c.globalAlpha=1;
   }
   c.restore();
  });
 }})};
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}
