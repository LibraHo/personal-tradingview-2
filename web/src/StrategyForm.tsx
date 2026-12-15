import {workspaceView} from './workspaceModel';
import {useState} from 'react';

const choices=[['day','次日全计划'],['hold','仓位安排'],['open','低开防守'],['buy','做 T 接回'],['break','突破回踩']];
type Projection={groups:{title:string;fields:{id:string;label:string}[]}[];text:string};
export default function StrategyForm({symbol,remaining,append,cancel}:{symbol:string;remaining:number;append:(text:string)=>void;cancel:()=>void}){
 const [kind,choose]=useState('day'),[ticker,setTicker]=useState(symbol),[values,fill]=useState<Record<string,string>>({});
 const {groups,text}=workspaceView<Projection>('navigation',{op:'strategy',kind,symbol:ticker,values});
 return <div className="strategy-form">
  <div className="desk-choices">{choices.map(([id,title])=><button key={id} aria-pressed={id===kind} onClick={()=>choose(id)}>{title}</button>)}</div>
  <label>标的<input value={ticker} maxLength={64} onChange={e=>setTicker(e.target.value)}/></label>
  {groups.map(g=><fieldset key={g.title}><legend>{g.title}</legend>{g.fields.map(f=><label key={f.id}>{f.label}
   <input value={values[f.id]||''} maxLength={240} placeholder={f.id==='open0'?'例如 09:45':f.id==='open1'?'例如 5 分钟收线':'选填'} onChange={e=>fill({...values,[f.id]:e.target.value})}/>
  </label>)}</fieldset>)}
  <div className="strategy-preview"><small>预览</small><p>{text||'填写标的和策略，空白项将自动省略。'}</p></div>
  {text.length>remaining&&<p role="alert">超过复盘字数上限，请精简后再添加。</p>}
  <div className="desk-title"><button onClick={cancel}>取消</button><button className="primary" disabled={!text||text.length>remaining} onClick={()=>append(text)}>加入策略草稿</button></div>
 </div>
}
