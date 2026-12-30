import {chanMode,showDivergence,sensitivity,modeLabels,type ChanMode,type ChanOptions} from './chanView';

// Keep these controls on the same JSON persistence path as other chart indicators.
export default function ChanParameters({params,onChange}:{params:ChanOptions;onChange:(raw:string)=>void}){
 const mode=chanMode(params),reference=mode==='reference';
 const patch=(key:string,value:unknown)=>onChange(JSON.stringify({...params,[key]:value}));
 const option=(key:string,title:string,initial=false)=>(
  <label style={{display:'flex',flexDirection:'row',alignItems:'center',gap:8,margin:0}}>
   <input type="checkbox" style={{width:16,height:16,margin:0,flexShrink:0}}
    checked={typeof params[key]==='boolean'?params[key]:initial} onChange={e=>patch(key,e.target.checked)}/>{title}
  </label>);
 const grid={display:'grid',gridTemplateColumns:'repeat(auto-fit,minmax(min(100%, 178px),1fr))',gap:12};
 return <div className="indicator-parameters">
  <div style={grid}>
   <label>结构模式<select value={mode} onChange={e=>patch('structureMode',e.target.value)}>
    {(Object.keys(modeLabels) as ChanMode[]).map(m=><option key={m} value={m}>{modeLabels[m]}</option>)}
   </select></label>
   <label>信号灵敏度<select value={sensitivity(params)} onChange={e=>patch('chanPolicy',e.target.value)}>
    <option value="strict">严格</option><option value="balanced">均衡</option><option value="early">灵敏</option>
   </select></label>
   <label>买卖点方向<select value={params.pointSide==='sell'||params.pointSide==='buy'?params.pointSide:'all'} onChange={e=>patch('pointSide',e.target.value)}>
    <option value="all">全部买卖点</option><option value="sell">只看卖点</option><option value="buy">只看买点</option>
   </select></label>
   {mode==='recursive'&&<label>中枢层级<select value={Number(params.centerLevel)||0} onChange={e=>patch('centerLevel',Number(e.target.value))}>
    <option value={0}>全部 · 笔 + 递归层</option><option value={-1}>仅递归层</option><option value={1}>L1 · 线段中枢</option>
    <option value={2}>L2</option><option value={3}>L3</option>
   </select></label>}
  </div>
  <small>{reference?'参考笔会随行情变化。查看完整锁笔买卖点请选「确认」并开启锁笔信号。':
   '结构采用锁定新笔。'}
   {mode==='recursive'&&' 紫色为笔中枢，L1 由确认线段构成，L2 及以上逐层递归。层级与 K 线周期独立。'}</small>
  <small>{sensitivity(params)==='strict'?'仅保留原模式信号。':sensitivity(params)==='balanced'?'分型成立后提示，背驰需至少两项动能减弱。':'未成笔时也可提示，背驰只需一项动能减弱。'} 预警基于新笔，可能撤销，不触发监控。</small>
  <strong>结构图层</strong>
  <div style={grid}>
   {option('pens','笔',true)}
   {!reference&&option('pendingPath','未确认走势 · 虚线',true)}
   {!reference&&option('skippedExtremes','笔内越界分型 · 空心菱形',true)}
   {option('centers',mode==='recursive'?'所选层级中枢':'笔中枢',true)}
   {mode!=='recursive'&&option('segmentCenters','线段中枢 · L1')}
   {option('segments','确认线段 · 橙色实线')}
   {reference&&option('referenceSegments','参考线段 · 虚线')}
   {reference&&option('merged','合并 K 线 · 随涨跌配色')}
   {reference&&option('six','六根合并 K 线成笔')}
   {!reference&&option('chanContext','区间套提示 · 另读次级别')}
  </div>
  {mode!=='recursive'&&<small>橙色实线与青色 L1 中枢使用同一组确认线段，可独立开关。紫色为笔中枢。{reference&&'参考线段取自参考笔，短虚线表示仍在形成。'}</small>}
  {!reference&&<small>蓝色实线为锁定笔。菱形表示间距不足的笔内新高或新低。长虚线指向待确认端点，短虚线跟随反向极值。紫色深浅区分前三笔重叠和延伸。标「待确认」的虚框随未确认走势显示，不参与监控。</small>}
  <strong>分型</strong>
  <div style={grid}>{option('fractals','成笔端点 · 顶红底绿',true)}{option('topFx','顶分型 · 顶')}{option('bottomFx','底分型 · 底')}</div>
  {reference&&<small>合并方向未定时为灰色。空心圆表示分型待确认，虚线表示未完成走势。</small>}
  <small>中枢左侧虚框表示进入笔首次触及该区间，实框表示三笔重叠区。虚框不提前确认中枢或买卖点。</small>
  <strong>买卖点与背驰</strong>
  <div style={grid}>
   {option('signals',reference?'参考候选':'锁笔信号',true)}
   {option('penDiv','笔顶背 / 笔底背',sensitivity(params)!=='strict')}
   {option('invalidSignals','已失效信号')}
   {option('rangeDiv','盘顶背 / 盘底背',showDivergence(params,false))}
   {option('trendDiv','趋顶背 / 趋底背',showDivergence(params,true))}
   {reference&&option('pendingDiv','等待反向笔 · 待确认')}
  </div>
  <small>{reference?'主图按历史拐点标注。MACD 对照使用固定参数 12、26、9。':'箭头指向笔端极值，标注的确认 K 线收盘后才可知。递归模式也只显示笔级信号。'}</small>
  <small>笔、盘、趋分别表示笔背离、盘整背驰和趋势背驰。同点的背离与背驰并列显示，方向筛选仅影响买卖点。点击可查看所有已开启的类型。</small>
  <small>笔背离比较相邻同向笔，不要求中枢。价格创新高或新低时，MACD 柱面积、柱峰值、DIF 极值中至少两项减弱才显示，灵敏模式只需一项。</small>
  <small>问号表示候选或待确认，× 表示失效。点击笔端点、箭头或背驰查看时间和依据。</small>
  <small>均衡和灵敏补充一、二类候选。二、三类重合时共用箭头，问号只标记未确认的那一项。</small>
  <small>笔级三买看向上离开后首次回试的低点，三卖看向下离开后首次反抽的高点。还需复核次级别走势。</small>
  <button type="button" onClick={()=>onChange('{}')}>恢复缠论默认参数</button>
 </div>;
}
