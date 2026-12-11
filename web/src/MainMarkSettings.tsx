import type {Indicator} from './indicators';
import {markDefinitions,markStyle,kdjThreshold,type MarkMode} from './mainMarks';
import './main-marks.css';

export default function MainMarkSettings({indicator,onChange}:{indicator:Indicator;onChange:(patch:Partial<Indicator>)=>void}){
 const rows=markDefinitions(indicator.name);
 if(!rows.length)return null;
 let p:Record<string,any>;
 try{p=JSON.parse(indicator.params);if(!p||typeof p!=='object'||Array.isArray(p))return null}catch{return null}
 const patch=(next:Record<string,unknown>)=>onChange({params:JSON.stringify({...p,...next})});
 const kdj=indicator.name.startsWith('KDJ');
 return <details className="main-mark-settings">
  <summary>主图标识</summary>
  <p>每项可单独设置。多项同时染色时，本表靠前的信号优先。跨指标时，指标列表中靠后的优先。</p>
  <div className="main-mark-grid">{rows.map(def=>{
   const {mode,color}=markStyle(def,p,indicator.colors);
   return <div className="main-mark-row" key={def.key}>
    <span>{def.label}</span><select aria-label={def.label+'主图标识'} value={mode}
     onChange={e=>patch({mainMarkModes:{...p.mainMarkModes,[def.key]:e.target.value as MarkMode}})}>
     <option value="off">关闭</option><option value="arrow">箭头</option><option value="candle">K 线染色</option>
    </select><input type="color" aria-label={def.label+'主图颜色'} value={color}
     onChange={e=>onChange({colors:{...indicator.colors,[def.key]:e.target.value}})}/>
   </div>;
  })}</div>
  {kdj&&<><div className="main-mark-filters">{([['limitGolden','goldenBelow','金叉交点小于'],['limitDead','deadAbove','死叉交点大于']] as const).map(([flag,key,label])=>
   <div key={flag}><label><input type="checkbox" checked={p[flag]!==false} onChange={e=>patch({[flag]:e.target.checked})}/>{label}</label>
    <input type="number" aria-label={label+'阈值'} min={0} max={100} step="any" disabled={p[flag]===false} key={String(p[key])} defaultValue={kdjThreshold(p,key)}
     onBlur={e=>{const el=e.currentTarget;if(el.value.trim()&&el.validity.valid)patch({[key]:el.valueAsNumber});else el.value=String(kdjThreshold(p,key))}}/>
   </div>)}</div><p>按 K、D 的交点判断，等于门槛时不标。取消勾选可显示该方向的全部交叉。K、D 同在 25 以下（含）或 75 以上（含）连续三根起标钝化。低位钝化后首次金叉标底部结构，高位钝化后首次死叉标顶部结构，对侧钝化会替换待确认方向。背离比较价格与 K 值的相邻同向峰谷，延后两根确认。</p></>}
  {indicator.name.startsWith('SIXPULSE')&&<p>按全部六项计数。进入六红、六绿时标一次。红数从三以上降到三、从三以下升到三时分别标记，连续三红不会重复。</p>}
  <p>这些设置仅影响主图显示。</p>
  <button type="button" onClick={()=>{
   const params={...p},colors={...indicator.colors};
   delete params.mainMarkModes;
   if(kdj)for(const key of ['limitGolden','goldenBelow','limitDead','deadAbove'])delete params[key];
   for(const def of rows)delete colors[def.key];
   onChange({params:JSON.stringify(params),colors});
  }}>恢复默认主图标识</button>
 </details>;
}
