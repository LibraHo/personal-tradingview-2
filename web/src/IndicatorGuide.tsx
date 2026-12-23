import {guideBlocks,macdBasics} from './guideContent';

export function IndicatorGuideContent({name}:{name:string}){
 if(name==='MACD')return <><a href="?view=indicator-guide#MACD" target="_blank" rel="noreferrer">查看 MACD 截图与逐项图例 ↗</a>
  {' '}<a href="?view=indicator-guide#MACD-observations" target="_blank" rel="noreferrer">指标观察 · 信号组合 ↗</a>
  {macdBasics.map(({text})=><p key={text}>{text}</p>)}</>;
 return <>{guideBlocks(name).map(({tag:Tag,text,href},i)=>Tag==='a'?
  <a key={i} href={href} target="_blank" rel="noreferrer">{text}</a>:<Tag key={i}>{text}</Tag>)}</>;
}
export default function IndicatorGuide({name}:{name:string}){
 return <details className="indicator-guide"><summary>指标教程 · 计算与读图</summary><IndicatorGuideContent name={name}/></details>;
}
