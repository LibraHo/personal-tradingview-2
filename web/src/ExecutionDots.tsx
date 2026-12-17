import {useEffect,useRef} from 'react';
import {createPortal} from 'react-dom';
import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import type {Execution,TradePoint} from './ChartMarks';
import type {Bar} from './indicators';
import './execution-dots.css';

export type ExecutionSelection={kind:TradePoint[1];rows:Execution[]};
const names={B:'买入',S:'卖出',T:'做 T'};
const sides:Record<string,string>={BUY:'买入',SELL:'卖出',BUY_BACK:'买回',SELL_SHORT:'卖空'};

// Native buttons follow the chart projection and keep touch/keyboard interaction
// separate from the canvas gesture handlers.
export function executionDots(root:HTMLElement,bars:Bar[],groups:TradePoint[],fills:Execution[],open:(v:ExecutionSelection)=>void):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const byTime=new Map(bars.map(bar=>[Number(bar.time),bar]));
 const layer=document.createElement('div');
 layer.className='execution-layer';
 const points=groups.map(([time,kind,indices])=>{
   const bar=byTime.get(time)!;
   const button=document.createElement('button');
   button.type='button';button.className='execution-dot';button.dataset.kind=kind;
   button.textContent=kind;button.hidden=true;
   button.title=names[kind]+' · '+indices.length+' 笔成交';
   button.setAttribute('aria-label',bar.trade_date+' '+button.title);
   button.onclick=e=>{e.stopPropagation();open({kind,rows:indices.map(i=>fills[i])})};
   layer.append(button);
   return {button,bar,kind,time};
 });
 const view={zOrder:()=>'top' as const,renderer:()=>({draw(target:any){
   const current=host;if(!current)return;
   const scale=current.chart.timeScale();
   target.useMediaCoordinateSpace(({mediaSize:{width,height}}:{mediaSize:{width:number;height:number}})=>{
     const occupied:{x:number;y:number}[]=[];
     for(const {button,bar,kind,time} of points){
       const x=scale.timeToCoordinate(time as UTCTimestamp);
       const price=current.series.priceToCoordinate(kind==='B'?bar.low:bar.high);
       if(x==null||price==null||x<0||x>width||price<0||price>height){button.hidden=true;continue}
       const clamp=(y:number)=>Math.max(11,Math.min(height-11,y));
       const left=Math.max(11,Math.min(width-11,x));
       while(occupied.length&&left-occupied[0].x>=21)occupied.shift();
       const anchor=clamp(price+(kind==='B'?16:-16));
       let y=anchor;
       for(let i=1;i<=2*Math.ceil(height/22)&&occupied.some(p=>Math.abs(p.y-y)<21);i++){
         y=clamp(anchor+(i%2?1:-1)*Math.ceil(i/2)*22*(kind==='B'?1:-1));
       }
       occupied.push({x:left,y});
       button.style.left=left+'px';
       button.style.top=y+'px';button.hidden=false;
     }
   });
 }})};
 return {attached(p){host=p;root.append(layer)},detached(){host=undefined;layer.remove()},paneViews:()=>[view]};
}

export function ExecutionDetails({value:{kind,rows},symbol,onClose}:{value:ExecutionSelection;symbol:string;onClose:()=>void}){
 const ref=useRef<HTMLDialogElement>(null);
 useEffect(()=>{const d=ref.current!;d.showModal();return ()=>d.close()},[]);
 return createPortal(<dialog className="execution-details" ref={ref} aria-label="成交明细" onCancel={onClose}
   onKeyDown={e=>e.stopPropagation()} onClick={e=>{e.stopPropagation();if(e.target===e.currentTarget)onClose()}}>
   <section>
     <header><strong>{names[kind]} · {rows.length} 笔成交</strong><button type="button" aria-label="关闭成交明细" onClick={onClose}>×</button></header>
     <p>{symbol}　{rows[0][2]} · {symbol.startsWith('US.')?'美东时间':'北京时间'}</p>
     <table><thead><tr><th>时间</th><th>方向</th><th>数量</th><th>成交价</th></tr></thead>
     <tbody>{rows.map(([,side,,qty,price,time],i)=><tr key={i}>
       <td>{time}</td><td>{sides[side]}</td><td>{qty}</td><td>{price}</td>
     </tr>)}</tbody></table>
   </section>
 </dialog>,document.body);
}
