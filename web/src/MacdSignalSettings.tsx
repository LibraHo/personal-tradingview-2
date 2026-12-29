import {macdDisplayItems,macdSides,macdSignalPairs,macdVisibility} from './macdVisibility';
import type {ReactNode} from 'react';

type Props={p:Record<string,any>;patch:(key:string,value:unknown)=>void;separate:boolean;children:ReactNode};
export default function MacdSignalSettings({p,patch,separate,children}:Props){
 const enabled=p.showPaneSignals!==false;
 const {shown}=macdVisibility({...p,showPaneSignals:true});
 return <section className="fy-options macd-hints">
   {separate&&
    <div className="macd-checks">
     {macdDisplayItems.map(([key,label])=><label key={key}>
      <input type="checkbox" checked={p[key]===true} onChange={e=>patch(key,e.target.checked)}/>{label}
     </label>)}
     <small>DIF、DEA 各自与上一根比较。</small>
    </div>}
   <div className="fy-heading">
    <label><input type="checkbox" aria-label="结构、背离与交叉标记" checked={enabled}
      onChange={e=>patch('showPaneSignals',e.target.checked)}/>结构、背离与交叉标记</label>
   </div>
   <div className="macd-checks">
    <label><input type="checkbox" checked={p.strictStructure!==false}
     onChange={e=>patch('strictStructure',e.target.checked)}/>严格确认顶底结构</label>
    <small>收盘创新高或新低，DIF 连续两根反向，每段同向柱最多确认一次。关闭恢复原规则。仅影响图表，监控和交易计划不变。</small>
   </div>
   <div className="macd-checks macd-pairs">
    {macdSignalPairs.map(([state,,bottom,top])=><div key={state}>
     {macdSides.map(side=>{
      const key=side+'.'+state;
      return <label key={key}><input type="checkbox" disabled={!enabled} checked={shown.has(key)}
       onChange={e=>patch('paneSignals',{...p.paneSignals,[key]:e.target.checked})}/>{side==='bottom'?bottom:top}</label>;
     })}
    </div>)}
    <div>
     <label><input type="checkbox" checked={p.structureLabels!==false} disabled={!enabled||!shown.size}
      onChange={e=>patch('structureLabels',e.target.checked)}/>显示信号文字</label>
     {separate&&<label><input type="checkbox" checked={p.crossReadout!==false} disabled={!enabled}
      onChange={e=>patch('crossReadout',e.target.checked)}/>金叉 / 死叉读数</label>}
    </div>
   </div>
   {children}
   {separate&&<details><summary>量能、金叉与计数说明</summary>
    <p>柱子沿用 MACD 配色。默认正柱为绿，负柱为红。同侧柱比前一根短时变浅，伸长或持平时用原色。</p>
    <p>量能虚线显示平滑后的 OBV 动量。零轴下抬头表示负向动量减弱，零轴上回落表示正向动量减弱。每根上升超过 0.001 亮一盏黄灯。缺成交量时暂停计算。黄灯不能证明资金净流入。</p>
    <p>钱袋标记 DIF 上穿 DEA 且 DIF 仍在零轴下方。② 标记 DEA 上穿零轴后，在正值区间内的第二次金叉。</p>
    <p>上一根负柱为最近 20 根中最低、当前柱值回升时标笑脸，随后 10 根内不重复提示。</p>
    <p>同侧连续柱在第 1、2、3、5、8、13、21、34、55 根标数。触零重计。图表密集时省略部分数字，移动光标可查看每根计数。未收线的提示可能变化。</p>
   </details>}
  </section>;
}
