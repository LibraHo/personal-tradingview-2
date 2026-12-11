import {guideBlocks} from './guideContent';

export function IndicatorGuideContent({name}:{name:string}){
 return <>{guideBlocks(name).map(({tag:Tag,text,href},i)=>Tag==='a'?
  <a key={i} href={href} target="_blank" rel="noreferrer">{text}</a>:<Tag key={i}>{text}</Tag>)}</>;
}
export default function IndicatorGuide({name}:{name:string}){
 return <details className="indicator-guide"><summary>指标教程 · 计算与读图</summary><IndicatorGuideContent name={name}/></details>;
}
