import {editableParameters,fields,lineWidths,lists,numberEdit,periodEdit,presets,standardDefaults} from './indicatorParameterModel';
import './macd-extension.css';
import MacdExtensionSettings from './MacdExtensionSettings';
import CapitalParameters from './CapitalParameters';
import IndicatorGuide from './IndicatorGuide';
import SixPulseSignalParameters from './SixPulseSignalParameters';
import AdvancedParameters from './AdvancedParameters';
import {advancedCatalog,advancedDefaults} from './advancedCatalog';
import {extraDefaults} from './extraIndicators';
import {useState} from 'react';
import type {Indicator} from './indicators';

import {indicatorLabels} from './indicatorLabels';
export {indicatorLabels};
export const indicatorDefaults:Record<string,Record<string,unknown>>={...extraDefaults,...advancedDefaults,...standardDefaults};
export default function IndicatorParameters({indicator,onChange,period}:{indicator:Indicator;period?:string;onChange:(params:string)=>void}){
 const [issue,setIssue]=useState('');
 const parsed=editableParameters(indicator.params);
 const p:Record<string,any>={period:fields.period.fallback,...indicatorDefaults[indicator.name],...parsed};
 const patch=(key:string,value:unknown)=>{onChange(JSON.stringify({...parsed,[key]:value}));setIssue('')};
 const numeric=(key:string)=>{
  const {label,min,max,step,fallback}=fields[key];
  return <label key={key}>{label}<input aria-label={indicator.name+' '+label} type="number" min={min} max={max} step={step}
   key={String(p[key])} defaultValue={p[key]??fallback} onBlur={e=>{
    const result=numberEdit(indicator.name,key,e.target.value,p);
    if('error' in result){setIssue(result.error);return}
    patch(key,result.value);
   }}/></label>;
 };
 const setPeriods=(periods:string|number[])=>{
  const result=periodEdit(periods,parsed);
  if('error' in result){setIssue(result.error);return}
  onChange(result.params);setIssue('');
 };
 if(indicator.name==='CHANLUN'){
  const option=(key:string,title:string,initial=false)=>(
   <label style={{display:'flex',flexDirection:'row',alignItems:'center',gap:8,margin:0}}>
    <input type="checkbox" style={{width:16,height:16,margin:0,flexShrink:0}} checked={p[key]??initial}
     onChange={e=>patch(key,e.target.checked)}/>{title}
   </label>);
  const grid={display:'grid',gridTemplateColumns:'repeat(auto-fit,minmax(min(100%, 178px),1fr))',gap:12};
  return <div className="indicator-parameters">
   <strong>结构与合并</strong>
   <div style={grid}>{option('pens','笔',true)}{option('centers','中枢',true)}
    {option('segments','线段 · 橙色连线')}{option('merged','合并 K 线 · 随涨跌配色')}
    {option('six','六根合并 K 线成笔')}</div>
   <strong>分型</strong>
   <div style={grid}>{option('fractals','成笔端点 · 顶红底绿',true)}{option('topFx','顶分型 · 顶')}{option('bottomFx','底分型 · 底')}</div>
   <small>合并框按向上、向下合并分别使用涨色、跌色，方向未定时为灰色。分型按合并后的 K 线识别。空心圆表示末端分型待确认，虚线表示未完成的线段。</small>
   <strong>背驰提示</strong>
   <div style={grid}>{option('trendDiv','趋势背驰',true)}{option('rangeDiv','盘整背驰',true)}
    {option('pendingDiv','等待反向笔 · 待确认')}</div>
   <small>按本周期 MACD（12、26、9）比较同向柱面积，关闭副图仍计算。可在 MACD 设置里开启背驰对照。</small>
  </div>;
 }
 if(indicator.name==='PRICE_GAP')return <div className="indicator-parameters">
  <div className="parameter-grid">
    <label>最小缺口（占前收 %）<input type="number" min="0" max="100" step="0.01" defaultValue={p.minPercent??0}
      onBlur={e=>{if(e.target.validity.valid&&e.target.value)patch('minPercent',e.target.valueAsNumber);else e.target.value=String(p.minPercent??0)}}/></label>
    <label>回看 K 线数<input type="number" min="2" max="1000" defaultValue={p.lookback??250}
      onBlur={e=>{if(e.target.validity.valid&&e.target.value)patch('lookback',e.target.valueAsNumber);else e.target.value=String(p.lookback??250)}}/></label>
    <label>向上缺口<input type="color" value={p.upColor??'#939393'} onChange={e=>patch('upColor',e.target.value)}/></label>
    <label>向下缺口<input type="color" value={p.downColor??'#939393'} onChange={e=>patch('downColor',e.target.value)}/></label>
  </div>
  <label><input type="checkbox" checked={p.labels!==false} onChange={e=>patch('labels',e.target.checked)}/> 标注未回补价格区间</label>
  <label><input type="checkbox" checked={!!p.showFilled} onChange={e=>patch('showFilled',e.target.checked)}/> 显示已回补缺口（虚框）</label>
  <small>部分回补只保留剩余区间。复权方式和交易时段会影响缺口。</small>
  <IndicatorGuide name={indicator.name}/>
 </div>;
 if(['CAPITAL_FLOW','CLASSIFIED_VWAP'].includes(indicator.name))return <div className="indicator-parameters"><CapitalParameters indicator={indicator} onChange={onChange}/><IndicatorGuide name={indicator.name}/><details><summary>高级参数（JSON）</summary><input className="params" aria-label={`${indicator.name} 高级参数`} value={indicator.params} onChange={e=>onChange(e.target.value)}/></details></div>;
 const list=lists.includes(indicator.name);
 const values=parsed.periods??(parsed.period?[parsed.period]:p.periods);
 return <div className="indicator-parameters">
  <small>{indicatorLabels[indicator.name]||indicator.name}{indicator.name==='EMA'?'：近期价格权重更高，周期以当前图表 K 线根数计。':indicator.name==='SMA'?'：最近 N 根收盘价的算术平均。':''}</small>
  {indicator.name==='SIXPULSE'&&<>
   <label><input type="checkbox" checked={p.motionCircles!==false} onChange={e=>patch('motionCircles',e.target.checked)}/> 用圆点显示六脉动量</label>
   {p.motionCircles!==false?<><label>圆点含义 <select value={p.approachSolid?'solid':'hollow'} onChange={e=>patch('approachSolid',e.target.value==='solid')}>
    <option value="hollow">○ 靠近变色线　● 其余</option>
    <option value="solid">● 靠近变色线　○ 其余</option>
   </select></label>
   <small>颜色和共振票数保持不变。同色时，距离比上一根缩短超过近期平均距离的 10% 才标记靠近。刚变色归入其余。</small></>:<small>当前使用原有的上下箭头。</small>}
  </>}
  {indicator.name==='SIXPULSE_SIGNAL'&&<SixPulseSignalParameters params={indicator.params} onChange={onChange}/>}
  {indicator.name==='KDJ'&&<label><input type="checkbox" checked={p.showAdhesion!==false} onChange={e=>patch('showAdhesion',e.target.checked)}/> 显示高低位粘合</label>}
  {Object.hasOwn(advancedCatalog,indicator.name)?<AdvancedParameters name={indicator.name} params={indicator.params} onChange={onChange}/>:indicator.name==='ORB5'?<><p>常规开盘9:30–9:35的最高/最低价；9:35收线后固定，当天独立显示。美股按美东时间，A股按北京时间。仅用于日内图。</p><div className="parameter-grid"><label>线宽<select aria-label="开盘高低线线宽" value={p.lineWidth} onChange={e=>patch('lineWidth',Number(e.target.value))}>{lineWidths.map(n=><option key={n}>{n}</option>)}</select></label><label>样式<select aria-label="开盘高低线样式" value={p.lineStyle} onChange={e=>patch('lineStyle',Number(e.target.value))}><option value={0}>实线</option><option value={1}>点线</option><option value={2}>虚线</option></select></label><label>延伸范围<select aria-label="开盘高低线延伸范围" value={p.extend} onChange={e=>patch('extend',e.target.value)}><option value="day">当天结束</option><option value="regular">常规收盘</option></select></label></div><div className="scope-chips">{[['showHigh','显示高点'],['showLow','显示低点'],['showLabels','显示价格标签']].map(([key,label])=><label key={key}><input type="checkbox" checked={p[key]!==false} onChange={e=>patch(key,e.target.checked)}/>{label}</label>)}</div></>:list?<><label>均线周期（逗号分隔）<input aria-label={`${indicator.name} 均线周期`} key={JSON.stringify(values)} defaultValue={values?.join(',')} placeholder="5,10,20" onBlur={e=>setPeriods(e.target.value)}/></label>{indicator.name!=='BBI'&&<div className="scope-chips">{presets.map(v=><button key={v.join()} onClick={()=>setPeriods(v)}>{v.join(' / ')}</button>)}</div>}</>:indicator.name==='MACD'?<><strong>本周期</strong><div className="parameter-grid">{numeric('fast')}{numeric('slow')}{numeric('signal')}</div><label><input type="checkbox" checked={p.structureHints!==false} onChange={e=>patch('structureHints',e.target.checked)}/> 结构提示（公开规则近似）</label><label><input type="checkbox" checked={p.divergences!==false} onChange={e=>patch('divergences',e.target.checked)}/> 常规顶底背离</label><label><input type="checkbox" checked={p.nearCross!==false} onChange={e=>patch('nearCross',e.target.checked)}/> 死叉不死 / 金叉不金</label><label><input type="checkbox" checked={p.structureLabels!==false} disabled={p.structureHints===false&&p.divergences===false&&p.nearCross===false} onChange={e=>patch('structureLabels',e.target.checked)}/> 显示信号文字</label><small>将交未交：柱长缩至本轮收缩前峰值的 30% 以内，期间可以触零。若收线始终未跨到另一侧，首次在原侧伸长时标记，下一根出现后确认。正柱标“死叉不死”，负柱标“金叉不金”。</small><small>金叉指 DIF 上穿 DEA，死叉指 DIF 下穿 DEA。柱值为 2 × (DIF − DEA)。从第二根负柱起，收盘价低于前一负柱段的最低收盘价，而本段 DIF 低点仍守住参考低点时，标记底钝化。若参照前两段中的较早一段，收盘价须同时跌破这两段的最低收盘价。钝化后 DIF 转升才确认底部结构。顶部按相反方向判断。DIF 比较取前两位有效数字。突破参考 DIF 极值或换柱段仍未确认时，钝化消失。常规背离比较价格与 DIF 同时出现的两个波峰或波谷，前后各取两根 K 线，标在第二根后续 K 线上。</small></>:indicator.name==='VWAP'?<label>重置边界<select aria-label="VWAP 重置边界" value={p.reset} onChange={e=>patch('reset',e.target.value)}><option value="session">每个交易时段</option><option value="day">每个交易日</option><option value="never">不重置</option></select></label>:indicator.name==='OBV'?<p>从已加载行情首根开始，以 0 为基准累加上涨量、减去下跌量；加载更早历史会改变基准，不设计算周期。</p>:indicator.name!=='CUSTOM'&&<div className="parameter-grid">{numeric('period')}{indicator.name==='STOCH'&&<>{numeric('smoothK')}{numeric('smoothD')}</>}{indicator.name==='BOLL'&&numeric('stddev')}{indicator.name==='ATR'&&numeric('multiplier')}</div>}
  {indicator.name==='MACD'&&indicator.pane!=='main'&&<MacdExtensionSettings indicator={indicator} p={p} patch={patch} period={period}/>}
  <IndicatorGuide name={indicator.name}/>
  {issue&&<div role="alert" className="side-error">{issue}</div>}
  <details><summary>高级参数（JSON）</summary><input className="params" aria-label={`${indicator.name} 高级参数`} value={indicator.params} onChange={e=>onChange(e.target.value)} spellCheck={false}/></details>
 </div>;
}
