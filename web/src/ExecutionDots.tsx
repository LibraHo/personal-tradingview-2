import {useEffect,useRef} from 'react';
import {createPortal} from 'react-dom';
import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import type {Execution,TradePoint} from './ChartMarks';
import type {Bar} from './indicators';
import {extremeBoxes} from './VisibleExtremes';
import './execution-dots.css';

export type ExecutionSelection={kind:TradePoint[1];rows:Execution[];anchor?:number;caption?:string};
const names={B:'买入',S:'卖出',T:'做 T'};
const sides:Record<string,string>={BUY:'买入',SELL:'卖出',BUY_BACK:'买回',SELL_SHORT:'卖空'};

// Native buttons follow the chart projection and keep touch/keyboard interaction
// separate from the canvas gesture handlers.
export function executionDots(root:HTMLElement,bars:Bar[],groups:TradePoint[],fills:Execution[],open:(v:ExecutionSelection)=>void,overlays:(number|null)[][]=[]):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const byTime=new Map(bars.map((bar,i)=>[Number(bar.time),i]));
 const layer=document.createElement('div');
 layer.className='execution-layer';
 // One interactive target per candle. Never mix premiums into the stock average.
 const points=groups.map(([time,groupKind,indices])=>{
   const index=byTime.get(time)!,bar=bars[index];
   const button=document.createElement('button');
   button.type='button';button.className='execution-dot';
   const rows=indices.map(i=>fills[i]),stock=rows.filter(r=>!r[6]);
   const options=stock.length!==rows.length;
   const buy=stock.some(r=>['BUY','BUY_BACK'].includes(r[1]));
   const sell=stock.some(r=>['SELL','SELL_SHORT'].includes(r[1]));
   const kind:TradePoint[1]=stock.length?(buy&&sell?'T':buy?'B':'S'):groupKind;
   // Rust already grouped the fills by candle and determined the side.
   // Mixed rights have no single call/put direction; retain one target.
   const rights=new Set(rows.flatMap(r=>r[6]?[r[6].right]:[]));
   const right=rights.size===2?'CP':rights.has('C')?'C':'P';
   const optionLabel=right==='CP'?'CP':right+kind;
   const optionTitle=right==='CP'?'看涨及看跌期权':(right==='C'?'看涨':'看跌')+'期权'+(kind==='T'?'双向成交':names[kind]);
   const qty=stock.reduce((sum,r)=>sum+Math.abs(r[3]),0);
   const anchor=qty?stock.reduce((sum,r)=>sum+r[4]*Math.abs(r[3]),0)/qty:bar.close;
   const caption=!stock.length?'正股当根收盘参考价':kind==='T'?'正股双边成交量加权均价':stock.length>1?'正股成交量加权均价':'正股成交价';
   const markerKind=!stock.length&&right==='CP'?'T':kind;
   button.dataset.kind=markerKind;
   if(!stock.length)button.dataset.contract=right;
   if(options&&stock.length)button.dataset.mixed='true';
   button.textContent=stock.length?kind:optionLabel;button.hidden=true;
   button.title=caption+' '+Number(anchor.toFixed(6))+' · '+(stock.length?names[kind]+(options?'及期权':''):optionTitle)+' · '+indices.length+' 笔成交';
   button.setAttribute('aria-label',bar.trade_date+' '+button.title);
   button.onclick=e=>{e.stopPropagation();open({kind,rows,anchor,caption})};
   layer.append(button);
   return {button,bar,kind:markerKind,time,index,anchor};
 });
 const view={zOrder:()=>'top' as const,renderer:()=>({draw(target:any){
   const current=host;if(!current)return;
   // The pane widget may be created after attachment or replaced during layout.
   if(!layer.parentElement?.isConnected){
     const plot=current.series.getPane().getHTMLElement()?.querySelector('.market-pane-plot');
     if(plot)plot.append(layer);
   }
   const scale=current.chart.timeScale();
   target.useMediaCoordinateSpace(({context,mediaSize:{width,height}}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
     const occupied:{x:number;y:number}[]=[];
     const labels=extremeBoxes.get(current.series)??[];
     const heading=root.parentElement?.querySelector<HTMLElement>('.candle-readout');
     const top=Math.min(height-10,(heading?.offsetHeight??0)+10);
     const bottom=height-10;
     for(const {button,bar,kind,time,index,anchor} of points){
       const x=scale.timeToCoordinate(time as UTCTimestamp);
       const price=current.series.priceToCoordinate(anchor);
       if(x==null||price==null||x<0||x>width||price<0||price>height){button.hidden=true;continue}
       const left=Math.max(10,Math.min(width-10,x));
       while(occupied.length&&left-occupied[0].x>=19)occupied.shift();
       // Follow the candle horizontally. Clear neighbouring wicks and visible
       // overlays even when several bars fit beneath a single button.
       let high=bar.high,low=bar.low;
       function include(i:number){
         high=Math.max(high,bars[i].high);low=Math.min(low,bars[i].low);
         for(const values of overlays){
           const v=values[i];
           if(v!=null&&Number.isFinite(v)){high=Math.max(high,v);low=Math.min(low,v)}
         }
       }
       include(index);
       for(const direction of [-1,1]){
         for(let i=index+direction;i>=0&&i<bars.length;i+=direction){
           const at=scale.timeToCoordinate(bars[i].time as UTCTimestamp);
           if(at==null||Math.abs(at-left)>13)break;
           include(i);
         }
       }
       const a=current.series.priceToCoordinate(high)??price;
       const b=current.series.priceToCoordinate(low)??price;
       const clear=(y:number)=>!occupied.some(p=>Math.abs(p.y-y)<19)&&
         !labels.some(r=>left>=r.left-10&&left<=r.right+10&&y>=r.top-10&&y<=r.bottom+10);
       const side=kind==='B'?1:-1;
       let y:number|undefined;
       for(const gap of [30,16]){
         for(const dir of [side,-side]){
           const start=dir===1?Math.max(a,b)+gap:Math.min(a,b)-gap;
           for(let pos=start;pos>=top&&pos<=bottom;pos+=dir*5){
             if(clear(pos)){y=pos;break}
           }
           if(y!==undefined)break;
         }
         if(y!==undefined)break;
       }
       // In a very short pane retain access to the trade at the nearest edge.
       if(y===undefined)y=Math.max(top,Math.min(bottom,price+side*30));
       const color=kind==='B'?'#cc3545':kind==='S'?'#087858':'#355fbd';
       context.save();
       context.strokeStyle=color;context.fillStyle=color;context.lineWidth=1;
       context.setLineDash([2,3]);context.beginPath();context.moveTo(x,price);context.lineTo(left,y);context.stroke();
       context.beginPath();context.arc(x,price,2,0,Math.PI*2);context.fill();context.restore();
       occupied.push({x:left,y});
       button.style.left=left+'px';
       button.style.top=y+'px';button.hidden=false;
     }
   });
 }})};
 return {attached(p){host=p},detached(){host=undefined;layer.remove()},paneViews:()=>[view]};
}

export function executionSections(rows:Execution[]){
 const sections=new Map<string,Execution[]>();
 for(const row of rows){
  const contract=row[6];
  const name=contract?(contract.right==='C'?'看涨':'看跌')+' · '+contract.code:'正股';
  const group=sections.get(name)??[];
  group.push(row);sections.set(name,group);
 }
 return [...sections].sort(([a],[b])=>a==='正股'?-1:b==='正股'?1:a.localeCompare(b));
}

export function ExecutionDetails({value:{kind,rows,anchor,caption},symbol,onClose}:{value:ExecutionSelection;symbol:string;onClose:()=>void}){
 const ref=useRef<HTMLDialogElement>(null);
 useEffect(()=>{const d=ref.current!;d.showModal();return ()=>d.close()},[]);
 return createPortal(<dialog className="execution-details" ref={ref} aria-label="成交明细" onCancel={onClose}
   onKeyDown={e=>e.stopPropagation()} onClick={e=>{e.stopPropagation();if(e.target===e.currentTarget)onClose()}}>
   <section>
     <header><strong>{rows.some(r=>r[6])?'成交明细':names[kind]} · {rows.length} 笔成交</strong><button type="button" aria-label="关闭成交明细" onClick={onClose}>×</button></header>
     <p>{symbol}　{rows[0][2]} · {symbol.startsWith('US.')?'美东时间':'北京时间'}</p>
     {caption&&<p>{caption} {anchor==null?'':Number(anchor.toFixed(6))}</p>}
     {executionSections(rows).map(([name,rows])=><div key={name} style={{marginTop:12,overflowWrap:'anywhere'}}>
     <strong>{name} · {rows.length} 笔</strong>
     {rows.length>1&&<p>{[true,false].map(buy=>{
       const part=rows.filter(r=>['BUY','BUY_BACK'].includes(r[1])===buy);
       const qty=part.reduce((sum,r)=>sum+Math.abs(r[3]),0);
       if(!qty)return null;
       const avg=part.reduce((sum,r)=>sum+r[4]*Math.abs(r[3]),0)/qty;
       return (buy?'买入 ':'卖出 ')+Number(qty.toFixed(8))+(rows[0][6]?' 张':' 股')+' · 均价 '+Number(avg.toFixed(6));
     }).filter(Boolean).join('　')}</p>}
     <table><thead><tr><th>时间</th><th>方向</th><th>数量</th><th>成交价</th></tr></thead>
     <tbody>{rows.map(([,side,,qty,price,time],i)=><tr key={i}>
       <td>{time}</td><td>{sides[side]}</td><td>{qty}</td><td>{price}</td>
     </tr>)}</tbody></table></div>)}
   </section>
 </dialog>,document.body);
}
