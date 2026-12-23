import {macdSides,macdSignalPairs,macdVisibility} from './macdVisibility';
import type {ReactNode} from 'react';

type Props={p:Record<string,any>;patch:(key:string,value:unknown)=>void;separate:boolean;children:ReactNode};
export default function MacdSignalSettings({p,patch,separate,children}:Props){
 const enabled=p.showPaneSignals!==false;
 const {shown}=macdVisibility({...p,showPaneSignals:true});
 const options=[
  ['fyEnergy','量能虚线'],['fyLight','零轴黄灯'],['fyFib','斐波那契计数'],
  ['fyLow','低位金叉 · 钱袋'],['fySecond','二次金叉 · ②'],['fyTurn','动能转折 · 笑脸'],
 ];
 return <>
  <section className="fy-options macd-hints">
   <div className="fy-heading">
    <label><input type="checkbox" aria-label="结构、背离与交叉标记" checked={enabled}
      onChange={e=>patch('showPaneSignals',e.target.checked)}/>{separate?'副图标记':'结构与交叉标记'}</label>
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
  </section>
  {separate&&<section className="fy-options">
   <div className="fy-heading">
    <label><input type="checkbox" checked={p.fengyun===true} onChange={e=>patch('fengyun',e.target.checked)}/>启用扩展</label>
    <small>量能、信号与计数</small>
   </div>
   {p.fengyun===true&&<>
   <div className="macd-checks">{options.map(([key,label])=><label key={key}>
    <input type="checkbox" checked={p[key]!==false} onChange={e=>patch(key,e.target.checked)}/>{label}
   </label>)}</div>
   <div className="macd-line-shade">
    <label><input type="checkbox" checked={p.fadeFallingLines===true} onChange={e=>patch('fadeFallingLines',e.target.checked)}/>下行时变浅</label>
    <small>DIF 和 DEA 各自与上一根比较。上行或持平保持原色，下行用同色系浅色。</small>
   </div>
   <details><summary>信号规则与读图</summary>
    <p>柱子沿用 MACD 配色。默认正柱为绿，负柱为红。同侧柱比前一根短时变浅，伸长或持平时用原色。</p>
    <p>灰线为平滑后的 OBV 动量，按近 100 根 DIF 波幅缩放。较上一根上升超过 0.001 时，零轴亮黄灯。缺成交量时暂停计算。黄灯不代表实际资金净流入。</p>
    <p>钱袋标记 DIF 上穿 DEA 且 DIF 小于 −0.1。② 标记 DEA 上穿零轴后，在正值区间内的第二次金叉。</p>
    <p>上一根负柱为最近 20 根中最低、当前柱值回升时标笑脸，随后 10 根内不重复提示。</p>
    <p>同侧连续柱在第 1、2、3、5、8、13、21、34、55 根标数。触零重计。图表密集时省略部分数字，移动光标可查看每根计数。未收线的提示可能变化。</p>
   </details>
   </>}
  </section>}
 </>;
}
