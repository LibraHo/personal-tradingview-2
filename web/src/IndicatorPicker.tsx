import IndicatorGuide from './IndicatorGuide';
import {fixedPeriodLabel,tdxCatalog} from './tdxIndicators';
import {useState} from 'react';
import {Search,Plus} from 'lucide-react';
import {indicatorLabels} from './IndicatorParameters';
import {indicatorPane} from './indicators';
import {searchIndicators} from './indicatorSearch';
import './indicator-picker.css';

type Pane='main'|'separate';
type Props={installed:string[];onConfigureDepth?:()=>void;names:string[];value:string;pane:Pane;marketLabel:string;onSelect:(name:string)=>void;onPaneChange:(pane:Pane)=>void;onAdd:(name:string,pane:Pane)=>void};
const quick=[{name:'MACD',label:'MACD'},{name:'CHANLUN',label:'缠论结构'},{name:'PRICE_GAP',label:'跳空缺口'},{name:'CAPITAL_FLOW',label:'资金流'},{name:'CLASSIFIED_VWAP',label:'分类 VWAP'},{name:'MSIGM8',label:'MACD突破'},{name:'SIXPULSE_SIGNAL',label:'六脉 · 主图上下车'},{name:'SIXPULSE',label:'六脉 · 六项共振'}];
const searchable={...indicatorLabels,MACD:indicatorLabels.MACD+' 平滑异同移动平均 量能 斐波那契 底背离 底部结构 死叉不死'};
export default function IndicatorPicker({installed,names,value,pane,marketLabel,onSelect,onPaneChange,onAdd,onConfigureDepth}:Props){
 const [query,setQuery]=useState(''),[notice,setNotice]=useState(''),[browse,setBrowse]=useState(false);
 const matches=searchIndicators(names,searchable,query),selected=matches.includes(value)?value:matches[0]||'';
 const depthMatch=Boolean(onConfigureDepth&&searchIndicators(['DEPTH'],{DEPTH:'盘口密集线 盘口挂单密集线 挂档密集线'},query).length);
 const resultCount=matches.length+Number(depthMatch);
 const changeQuery=(next:string)=>{setQuery(next);setNotice('');if(!next.trim())setBrowse(false);const found=searchIndicators(names,searchable,next);if(found.length&&!found.includes(value))onSelect(found[0])};
 const showResults=!!query.trim()||browse;
 const add=(name:string,target:Pane)=>{
  if(installed.includes(name))return;
  const formula=tdxCatalog[name];
  target=formula?.pane||target;
  onAdd(name,target);
  setNotice(`已添加「${indicatorLabels[name]||name}」到${marketLabel}${target==='main'?'主图':'副图'}${formula?.period?'，切到'+fixedPeriodLabel(formula.period)+'查看。':''}`);
 };
 return <section className="indicator-picker" aria-label="查找与添加指标">
  <small className="indicator-picker-market">添加到当前市场：{marketLabel}</small>
  <div className="indicator-quick-add"><span>快捷添加</span>{quick.filter(item=>names.includes(item.name)).map(item=><button type="button" key={item.name} disabled={installed.includes(item.name)} aria-label={`${installed.includes(item.name)?'已添加':'快速添加'} ${item.label}`} onClick={()=>add(item.name,indicatorPane({name:item.name}))}>{installed.includes(item.name)?'✓':<Plus size={12}/>} {item.label}</button>)}</div>
  <div className="indicator-search"><Search size={16} aria-hidden="true"/><input type="search" aria-label="搜索指标" placeholder="搜索名称或简称，如 MACD、突破、六脉" value={query} onChange={e=>changeQuery(e.target.value)}/>{query&&<button type="button" aria-label="清除指标搜索" onClick={()=>changeQuery('')}>清除</button>}{showResults&&<span role="status">{resultCount} 项</span>}</div>
  {!query.trim()&&<button type="button" className="indicator-browse" aria-expanded={browse} onClick={()=>setBrowse(!browse)}>{browse?'收起指标列表':`浏览全部 ${names.length+Number(!!onConfigureDepth)} 个指标`}</button>}
  {showResults&&<><div className="indicator-search-results" role="group" aria-label="指标搜索结果">{depthMatch&&<button type="button" onClick={onConfigureDepth}><span>盘口密集线</span><small>设置主图指标</small></button>}{matches.map(name=><button type="button" key={name} aria-label={`选择 ${indicatorLabels[name]||name}`} aria-pressed={selected===name} onClick={()=>onSelect(name)}><span>{indicatorLabels[name]||name}</span><small>{installed.includes(name)?'已添加 · ':''}{indicatorPane({name})==='main'?'主图':'副图'}</small></button>)}</div>
  {matches.length>0&&<div className="add-indicator"><span className="indicator-selected">{selected?`已选：${indicatorLabels[selected]||selected}`:'请选择指标'}</span><select aria-label="新指标绘制位置" disabled={!selected||indicatorPane({name:selected,pane:'main'})===indicatorPane({name:selected,pane:'separate'})} value={pane} onChange={e=>onPaneChange(e.target.value as Pane)}><option value="main">主图叠加</option><option value="separate">独立副图</option></select><button type="button" className="primary" disabled={!selected||installed.includes(selected)} onClick={()=>selected&&add(selected,pane)}>{installed.includes(selected)?'已添加':<><Plus size={14}/>添加指标</>}</button></div>}</>}
  {showResults&&selected&&<IndicatorGuide key={selected} name={selected}/>}
  {!resultCount&&<p className="indicator-search-empty">没有找到“{query}”，试试中文名称或英文简称。</p>}
  {showResults&&selected==='MACD'&&<small>在 MACD 设置中勾选「启用扩展」可显示量能和计数。</small>}
  {notice&&<p className="indicator-add-notice" role="status">{notice}</p>}
 </section>;
}
