import IndicatorAppearance from './IndicatorAppearance';
import type {Indicator} from './indicators';
import {DAILY} from './enhancedMacd';
import {secondPeriod,secondPeriods,periodName,upperColors} from './macdExtension';
import {chartMacd} from './indicatorParameterModel';
import {defaults} from './enhancedMacd';

type Props={indicator:Indicator;p:Record<string,unknown>;patch:(key:string,value:unknown)=>void;period?:string};
export default function MacdExtensionSettings({p,patch,period,indicator}:Props){
  const pair=period?secondPeriod(period,p.secondPeriod):null;
  const independent=pair&&pair.large!==DAILY&&pair.large%pair.small!==0;
  const synced=Number(p.secondPeriod||30)!==DAILY&&p.secondSync!==false;
  const [fast,slow,signal]=chartMacd(p);
  const toggle=(key:string,label:string,initial=false)=><label className="macd-switch">
    <input type="checkbox" checked={initial?p[key]!==false:p[key]===true} onChange={e=>patch(key,e.target.checked)}/><span>{label}</span>
  </label>;
  const numeric=(key:keyof typeof defaults|'gapPercent',label:string,base:number=key==='gapPercent'?20:defaults[key],min=1,max=200,step=1)=>{
    const field='second_'+key;
    return <label>{label}<input type="number" min={min} max={max} step={step} key={String(p[field]??base)}
      defaultValue={Number(p[field]??base)} onBlur={e=>{
        const value=e.currentTarget.valueAsNumber;
        if(!e.currentTarget.validity.valid||!Number.isFinite(value)){
          e.currentTarget.value=String(p[field]??base);return;
        }
        if(value!==(p[field]??base))patch(field,value);
      }}/></label>;
  };
  return <>
   <fieldset className="macd-extension">
    <legend>本周期 · 缠论联动</legend>
    {toggle('chanComparison','显示缠论背驰对照')}
    {p.chanComparison===true&&<small>需开启主图缠论。仅标最近一组，灰色为参照段，粉色为比较段。面积比按缠论固定参数 12、26、9 计算，不随副图参数改变。</small>}
   </fieldset>
   <fieldset className="macd-extension">
    <legend>第二周期</legend>
    {toggle('secondEnabled','上方增加独立 MACD 副图')}
    {p.secondEnabled===true&&<>
      {Number(p.secondPeriod||30)!==DAILY&&toggle("secondSync","与直接打开该周期的 MACD 同步（仅已收线）",true)}
      <div className="parameter-grid">
        <label>第二周期<select value={Number(p.secondPeriod||30)} onChange={e=>patch('secondPeriod',Number(e.target.value))}>
          {secondPeriods.map(n=><option key={n} value={n}>{periodName(n)}</option>)}
        </select></label>
        <label>上图线型<select value={p.secondLineStyle==='dashed'?'dashed':'solid'} onChange={e=>patch('secondLineStyle',e.target.value)}>
          <option value="solid">实线</option>
          <option value="dashed">虚线</option>
        </select></label>
        {!synced&&<label>更新方式<select value={p.secondMode==='close'?'close':'trial'} onChange={e=>patch('secondMode',e.target.value)}>
          <option value="trial">{independent?'按所选周期更新':pair?'每 '+pair.small+' 分钟试算':'随本周期试算'}</option>
          <option value="close">{pair?periodName(pair.large)+'收线确认':'第二周期收线确认'}</option>
        </select></label>}
      </div>
      {synced?<small>读取所选周期行情，使用本指标的标准参数和提示开关。关闭同步后可独立设置试算与信号。</small>:independent?<small>上图独立读取{periodName(pair.large)} K 线，下图为{periodName(pair.small)}。光标显示当前区间最后一个有效读数。</small>:pair?<small>上方 {periodName(pair.large)}，下方 {pair.small} 分钟。{p.secondMode==='close'?'每次收线画一个点和一根柱，光标读数沿用最近的确认值。':'每根小周期都用上一根已收线的大周期 EMA 试算。'}</small>:
        <small>当前只显示本周期 MACD。切换到小于{periodName(Number(p.secondPeriod||30))}的 K 线时，自动显示第二周期。</small>}
      {pair?.large===DAILY&&<small>按常规交易时段计算，每个交易日收盘确认一次。</small>}
      <details><summary>上图配色与柱状图</summary>
      <IndicatorAppearance indicator={{...indicator,title:'第二周期 MACD',colors:upperColors(indicator,p)}}
        onChange={v=>patch('secondColors',v.colors)}/>
      {toggle('secondHistogram','显示上图 MACD 柱',true)}
      {p.secondHistogram!==false&&<label>上图柱不透明度　{Number(p.secondOpacity??80)}%
        <input type="range" aria-label="上图柱不透明度" min={10} max={100} step={5} value={Number(p.secondOpacity??80)}
          onChange={e=>patch('secondOpacity',Number(e.target.value))}/>
      </label>}
      </details>
      {!synced&&<><details><summary>交叉、结构与背离提示</summary>
      <div className="scope-chips">
        {toggle('secondStructure','顶部 / 底部结构与钝化')}
        {toggle('secondRegularDivergences','常规顶底背离')}
        {toggle('secondNearCross','死叉不死 / 金叉不金')}
        {toggle('secondDivergences','分型背离与失效')}
        {toggle('secondCross','交叉、折返与撤销')}
        {toggle('secondAdhesion','双线粘合',p.secondCross===true)}
        {toggle('secondLabels','标注文字',true)}
      </div>
      {(p.secondAdhesion??p.secondCross)===true&&<>
        {numeric('gapPercent','粘合阈值（%）',20,1,50)}
        <small>连续两根 DIF 与 DEA 的间距不超过此前 20 根最大间距的设定比例，标注粘合。交叉仍按原时间记录。</small>
      </>}
      {p.secondStructure===true&&<small>移动光标到钝化点，可查看收盘价与 DIF 的比较值。DIF 按两位有效数字截取。结构按第二周期已收线的 K 线判断，规则与本周期 MACD 一致。</small>}
      </details>
      <details><summary>第二周期参数与读数</summary>
        <div className="parameter-grid">
          {numeric('bFast','快线',fast)}{numeric('bSlow','慢线',slow)}{numeric('bSignal','信号线',signal,2)}
          {numeric('pivot','分型左右根数',2,1,20)}{numeric('near','接近系数',.25,0,1,.01)}
        </div>
        {Number(p.second_bFast??fast)>=Number(p.second_bSlow??slow)&&<small role="alert">快线应小于慢线，当前沿用本周期参数。</small>}
        {toggle('secondJoint','显示两周期联动状态')}
        {toggle('secondCritical','显示临界价与距离')}
        {p.secondMode!=='close'&&toggle('secondMotion','显示试算 H、V、A')}
        {toggle('secondFilter','过滤震荡区间的信号')}
        {p.secondFilter===true&&<div className="parameter-grid">
          {numeric('window','回看根数')}{numeric('zero','过零次数 ≥')}{numeric('cross','交叉次数 ≥')}
          {numeric('strength','|DIF|/ATR ≤',.15,0,5,.01)}{numeric('er','ER ≤',.25,0,1,.01)}
          {numeric('adx','ADX ≤')}{numeric('votes','至少命中',3,1,5)}
        </div>}
      </details></>}
    </>}
  </fieldset></>;
}
