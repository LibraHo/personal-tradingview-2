import {useEffect,useRef,useState} from 'react';
import {gapOverlay} from './src/priceGaps';
import {macdPanes,secondLayer,secondLineStyle,stripRatio} from './src/macdExtension';
import {macdLayers} from './src/mainMarks';
import {macd} from './src/indicatorMath';
import {loadEngine} from './src/rustCandleChart';
import {createMarketChart} from './src/timeAxis';
import {addMainCandles} from './src/mainCandleSeries';
import {candleStyle,defaultCandleAppearance} from './src/candleAppearance';
import {addIndicatorPlot} from './src/indicatorPlot';
import {plotSettings,seriesPlan,plotRows,candleRows} from './src/histogramColors';
import {chartSignalMarkers} from './src/chartSignalMarkers';
import MacdExtensionSettings from './src/MacdExtensionSettings';
import './src/macd-extension.css';
import type {Time,UTCTimestamp} from 'lightweight-charts';
import type {Bar,Indicator} from './src/indicators';

const kernel=await loadEngine();
const format=new Intl.DateTimeFormat('zh-CN',{timeZone:'America/New_York',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
const clock=(v:number)=>format.format(v*1000);
export function MacdExample({bars,period}:{bars:Bar[];period:number}){
  const [p,set]=useState<Record<string,unknown>>({fast:12,slow:26,signal:9,secondEnabled:true,secondStructure:true,secondCross:true,secondMode:"close"});
  const base:Indicator={id:'macd',name:'MACD',pane:'separate',params:JSON.stringify(p),visible:true};
  const [count,seek]=useState(bars.length);
  useEffect(()=>seek(bars.length),[bars]);
  const root=useRef<HTMLDivElement>(null);
  const patch=(key:string,value:unknown)=>set(old=>({...old,[key]:value}));
  useEffect(()=>{
    const sample=bars.slice(0,count);
    const items=macdPanes([base],period+'m');
    const module=kernel;
    const chart=createMarketChart(root.current!,module,{
      autoSize:true,layout:{fontSize:11,panes:{enableResize:true},background:{color:'#0e1624'},textColor:'#a2b3ca'},
      grid:{vertLines:{color:'#1b293b'},horzLines:{color:'#1b293b'}},
      timeScale:{timeVisible:true,secondsVisible:false,tickMarkFormatter:(t:Time)=>clock(Number(t))},
      localization:{timeFormatter:(t:Time)=>clock(Number(t))}
    });
    const appearance=defaultCandleAppearance('US');
    const {options,fill}=candleStyle(appearance);
    const candle=addMainCandles(chart,module,options);
    candle.setData(candleRows(sample,[],fill));
    if(p.showGaps!==false)candle.attachPrimitive(gapOverlay(sample,{showFilled:p.showFilled===true}));
    const cleanup:(()=>void)[]=[];
    for(const [i,{ind,extra}] of items.entries()){
      const layer=extra?secondLayer(sample,extra,true,false,Infinity):
        macdLayers(ind,sample,macd(sample.map(r=>r.close),12,26,9),p,false);
      const plots:Record<string,(number|null)[]>=layer.plotted;
      const keys=Object.keys(plots);
      const {order}=seriesPlan(ind,keys);
      for(const idx of order){
        const k=keys[idx];
        const plot=plotSettings(ind,k,idx,appearance,true,layer.structure);
        if(plot.hidden)continue;
        const series=addIndicatorPlot(chart,module,plot.histogram,extra&&!plot.histogram?{...plot.options,...secondLineStyle(extra.params)}:plot.options,i+1,plot.histogram&&'opacity' in layer?layer.opacity:undefined);
        series.setData('data' in layer?layer.data(plot,plots[k]):plotRows(plot,sample,plots[k]));
        if(k==='macd'&&layer.signals?.length){
          const plugin=chartSignalMarkers(chart,module,series,layer.signals.map(s=>({time:sample[s.index].time as UTCTimestamp,...s.marker})));
          cleanup.push(()=>plugin.detach());
        }
      }
      if(extra)chart.panes()[i+1].setStretchFactor(stripRatio);
      const badge=document.createElement('div');
      badge.style.cssText='position:absolute;max-width:95%;left:8px;top:4px;color:#c9d9f0;background:#101b2cda;padding:3px 7px;font-size:12px;pointer-events:none;z-index:5';
      const text=(j:number)=>{
        const {macd,signal}=layer.plotted;
        const f=(n:number|null)=>n==null?'—':n.toFixed(3);
        badge.textContent=(ind.title||'MACD · '+period+' 分钟')+'　DIF '+f(macd[j])+'　DEA '+f(signal[j])+(plots.hist?'　柱 '+f(plots.hist[j]):'')+
          ('detail' in layer?'　'+layer.detail(j):'');
      };
      text(sample.length-1);
      chart.subscribeCrosshairMove(e=>text(e.time?sample.findIndex(b=>b.time===e.time):sample.length-1));
      const frame=requestAnimationFrame(()=>{
        const parent=chart.panes()[i+1]?.getHTMLElement();
        if(parent){if(!parent.style.position)parent.style.position='relative';parent.append(badge)}
      });
      cleanup.push(()=>{cancelAnimationFrame(frame);badge.remove()});
    }
    chart.timeScale().setVisibleLogicalRange({from:Math.max(0,sample.length-142),to:sample.length+3});
    return ()=>{for(const fn of cleanup)fn();chart.remove()};
  },[p,bars,count,period]);
  return <>
    <div className="example">
      <div ref={root} style={{height:macdPanes([base],period+'m').length===2?615:465,minWidth:0}}/>
      <aside><h2>主图</h2>
        <label><input type="checkbox" checked={p.showGaps!==false} onChange={e=>patch('showGaps',e.target.checked)}/> 跳空缺口</label>
        {p.showGaps!==false&&<label><input type="checkbox" checked={p.showFilled===true} onChange={e=>patch('showFilled',e.target.checked)}/> 显示已回补</label>}
        <h2>MACD 设置</h2>
        <MacdExtensionSettings indicator={base} p={p} period={period+'m'} patch={patch}/>
        <p>本周期 · {period} 分钟</p>
        <label><input type="checkbox" checked={p.divergences!==false} onChange={e=>patch('divergences',e.target.checked)}/> 顶背离 / 底背离</label>
        <label><input type="checkbox" checked={p.structureHints!==false} onChange={e=>patch('structureHints',e.target.checked)}/> 结构提示</label>
        <label><input type="checkbox" checked={p.nearCross!==false} onChange={e=>patch('nearCross',e.target.checked)}/> 死叉不死 / 金叉不金</label>
      </aside>
    </div>
    <div style={{display:'flex',alignItems:'center',gap:12,marginTop:10}}>历史回放
      <button disabled={count<=150} onClick={()=>seek(count-1)}>前一根</button>
      <input style={{flex:1}} type="range" min={150} max={bars.length} value={count} onChange={e=>seek(+e.target.value)}/>
      <button disabled={count===bars.length} onClick={()=>seek(count+1)}>后一根</button>
      <button onClick={()=>seek(bars.length)}>最新</button>
    </div>
  </>;
}
