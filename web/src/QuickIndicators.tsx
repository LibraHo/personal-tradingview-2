import {editableParameters} from './indicatorParameterModel';
import {PaneGrip} from './PaneGrip';
import {advancedCatalog,advancedDefaults} from './advancedCatalog';
import {useEffect,useLayoutEffect,useId,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {X,GripVertical,ChartNoAxesCombined} from 'lucide-react';
import {useDepthSettings} from './depthSettings';
import {indicatorPane,type Indicator} from './indicators';
import {indicatorLabels} from './IndicatorParameters';
import {fixedPeriodLabel,isChiefResonance,tdxAvailable,tdxCatalog} from './tdxIndicators';

function scopeReason(i:Indicator,index:number,period:string,symbol:string){
 const formula=tdxCatalog[i.name];
 if(formula?.market&&!tdxAvailable(i.name,symbol))return '仅用于沪深 A 股个股';
 if(formula?.period&&formula.period!==period)return '仅用于'+fixedPeriodLabel(formula.period);
 if(isChiefResonance(i.name)&&!tdxAvailable(i.name,symbol))return '仅用于个股价量分析';
 if(Array.isArray(i.charts)&&!i.charts.includes(index))return '未用于此图';
 if(Array.isArray(i.periods)&&!i.periods.includes(period))return '未用于此周期';
 if(i.name==='ORB5'&&(['1d','1w','1mo'].includes(period)||(!symbol.startsWith('US.')&&period==='240m')))return '仅用于日内图';
 return '';
}
function description(i:Indicator){if(i.name==='CHANLUN')return '笔、中枢与背驰';if(i.name==='MSIGM8')return 'MACD 拐点突破 · 绿买红卖 · 主图信号';if(i.name==='SIXPULSE_SIGNAL')return '主图提示 · 可排除 RSI · 不自动下单';if(i.name==='SIXPULSE')return 'MACD · KDJ · RSI · LWR · BBI · MTM';try{const p=JSON.parse(i.params);if(Object.hasOwn(advancedCatalog,i.name))return advancedCatalog[i.name].fields.map(f=>p[f.key]??advancedDefaults[i.name][f.key]).join(' / ');if(p.periods)return p.periods.join(' / ');if(i.name==='MACD')return `${p.fast??12} / ${p.slow??26} / ${p.signal??9}`;if(i.name==='STOCH')return `${p.period??14} / ${p.smoothK??3} / ${p.smoothD??3}`;return p.period?`${p.period} 周期`:''}catch{return '参数待修正'}}
export default function QuickIndicators({indicators,index,period,symbol,onToggle,onParams,move,lineSets,onLines}:{
 onParams:(id:string,params:string)=>void;
 lineSets:{id:string;lines:{key:string;label:string;color:string;hidden:boolean}[]}[];
 onLines:(id:string,hidden:string[])=>void;move:(ids:string[],from:string,to:string)=>void;indicators:Indicator[];index:number;period:string;symbol:string;onToggle:(id:string,visible:boolean)=>void}){
 const isUS=symbol.startsWith('US.');
 const depth=useDepthSettings(symbol);
 const [open,setOpen]=useState(false),[pos,setPos]=useState({left:8,top:80,maxHeight:500});
 const button=useRef<HTMLButtonElement>(null),panel=useRef<HTMLDivElement>(null),id=useId();
 useEffect(()=>{setOpen(false)},[index,period,symbol]);
 useLayoutEffect(()=>{
  if(!open)return;
  const place=()=>{const r=button.current?.getBoundingClientRect();if(r){const top=Math.min(r.bottom+8,window.innerHeight-160);setPos({left:Math.max(8,Math.min(r.left,window.innerWidth-352)),top,maxHeight:Math.max(140,window.innerHeight-top-12)})}};
  const outside=(e:PointerEvent)=>{if(!panel.current?.contains(e.target as Node)&&!button.current?.contains(e.target as Node))setOpen(false)};
  const key=(e:KeyboardEvent)=>{if(e.key==='Escape'){setOpen(false);button.current?.focus()}};
  place();panel.current?.querySelector<HTMLButtonElement>('button')?.focus();
  document.addEventListener('pointerdown',outside);document.addEventListener('keydown',key);window.addEventListener('resize',place);window.addEventListener('scroll',place,true);
  return()=>{document.removeEventListener('pointerdown',outside);document.removeEventListener('keydown',key);window.removeEventListener('resize',place);window.removeEventListener('scroll',place,true)};
 },[open]);
 const shown=(i:Indicator)=>i.visible&&!scopeReason(i,index,period,symbol);
 const subplots=indicators.filter(i=>indicatorPane(i)==='separate');
 const displayed=subplots.filter(shown);
 const count=indicators.filter(shown).length+Number(isUS&&depth.settings.enabled);
 return <><button ref={button} className="quick-indicator-trigger" title="指标快捷开关" aria-label="指标快捷开关" aria-expanded={open} aria-controls={open?id:undefined} onClick={()=>setOpen(v=>!v)}><ChartNoAxesCombined/><span>指标</span> <small>{count}</small></button>{open&&createPortal(<div ref={panel} id={id} className="quick-indicator-panel" role="dialog" aria-label="指标快捷开关" style={pos}>
  <header><strong>指标快捷开关</strong><button aria-label="关闭指标快捷开关" onClick={()=>{setOpen(false);button.current?.focus()}}><X size={16}/></button></header>
  {(['main','separate'] as const).map(pane=>{const items=pane==='separate'?[...displayed,...subplots.filter(i=>!shown(i))]:indicators.filter(i=>indicatorPane(i)===pane);const showDepth=pane==='main'&&isUS;return (items.length>0||showDepth)&&<section key={pane}><h4>{pane==='main'?'主图叠加':'独立副图'}{pane==='separate'&&displayed.length>1&&<small>拖动左侧手柄排序</small>}</h4>{showDepth&&<label><span><strong>盘口密集线</strong><small>{symbol} · 按股票保存</small></span><input type="checkbox" aria-label="盘口密集线 显示" checked={depth.settings.enabled} disabled={!depth.ready} onChange={e=>depth.patch({enabled:e.target.checked})}/></label>}{items.map((i,n)=>{const reason=scopeReason(i,index,period,symbol);const plotted=pane==="separate"&&shown(i);const mode=plotted&&i.name==='MACD'?editableParameters(i.params):null;const lines=shown(i)?lineSets.find(s=>s.id===i.id)?.lines:undefined;const detail=reason||(lines&&lines.length>1?'':description(i));return <div className="quick-slot" key={i.id} data-subplot={plotted?i.id:undefined}>{pane==="separate"&&(plotted&&displayed.length>1?<PaneGrip id={i.id} move={move} slots={()=>Array.from(panel.current!.querySelectorAll<HTMLElement>('[data-subplot]'),element=>({id:element.dataset.subplot!,element}))}/>:<span className="grip-placeholder" aria-hidden="true"><GripVertical size={18}/></span>)}<label className={reason?'unavailable':''}><span><strong>{i.title||indicatorLabels[i.name]||i.name}{items.some((x,j)=>j!==n&&x.name===i.name)&&` · ${n+1}`}</strong>{detail&&<small>{detail}</small>}</span><input type="checkbox" aria-label={`${i.title||i.name} ${i.id} 显示`} checked={i.visible&&!reason} disabled={!!reason} onChange={e=>onToggle(i.id,e.target.checked)}/></label>
   {mode&&<div className="quick-lines"><button type="button" className="fy-shortcut" role="switch" aria-label="MACD 扩展" aria-checked={mode.fengyun===true}
     onClick={()=>onParams(i.id,JSON.stringify({...mode,fengyun:mode.fengyun!==true}))}>扩展<span/></button></div>}
   {lines&&lines.length>1&&<div className="quick-lines" role="group" aria-label={i.name+' 单线显隐'}>
    {lines.map(line=><button type="button" key={line.key} aria-pressed={!line.hidden}
      disabled={!line.hidden&&lines.filter(l=>!l.hidden).length===1} title="保留至少一条线，关闭整组请用右侧勾选框"
      onClick={()=>onLines(i.id,lines.filter(l=>l===line?!l.hidden:l.hidden).map(l=>l.key))}>
      <i style={{background:line.color}}/>{line.label}</button>)}
    {lines.some(l=>l.hidden)&&<button type="button" onClick={()=>onLines(i.id,[])}>全显</button>}
   </div>}</div>})}</section>})}
  {!isUS&&!indicators.length&&<p className="quick-indicator-empty">尚未添加指标。</p>}
  <footer>添加指标、参数与配色：右上角「设置 → 指标管理」</footer>
 </div>,document.body)}</>;
}
