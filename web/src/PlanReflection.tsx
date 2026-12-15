import {useState} from 'react';
import {ledgerRequest,type Plan,type Reflection} from './tradeBookClient';
import type {ReviewMarket} from './reviewClient';

const prompts = [
  ['why','当时为什么这样做？','触发了什么条件？当时依据是什么？'],
  ['outcome','执行和结果如何？','对照成交与计划，记录偏差、原因和影响。'],
  ['next_step','下次怎么做？','写下一条可以执行或验证的改进。'],
] as const;

export function ReflectionSummary({value}:{value:Reflection}){
  return <dl className="reflection-summary">{prompts.map(([key,label])=>
    <div key={key}><dt>{label}</dt><dd>{value[key]}</dd></div>)}</dl>;
}

export function PlanReflection({plan,market,onSaved}:{plan:Plan;market:ReviewMarket;onSaved:()=>void}){
  const [editing,edit]=useState(false);
  const [draft,change]=useState<Reflection>(plan.reflection??{why:'',outcome:'',next_step:''});
  const [busy,wait]=useState(false);
  const [error,fail]=useState('');
  const closed=plan.status==='closed';
  if(!closed&&plan.status!=='active')return null;

  async function save(){
    const {id,symbol,period,side,trigger,size,stop,revision}=plan;
    wait(true);
    fail('');
    try{
      await ledgerRequest(market,'plans/'+id,'PUT',{
        symbol,period,side,trigger,size,stop,revision,status:'closed',
        ...(closed?{reflection:draft}:{}),
      });
      onSaved();
    }catch(e){fail((e as Error).message)}
    finally{wait(false)}
  }

  return <section className="plan-reflection">
    <h3>{closed?(plan.reflection?'我的复盘':'执行完成 · 待复盘'):'执行中'}</h3>
    {!closed?<div className="book-links">
      <button disabled={busy} onClick={()=>void save()}>确认执行完成</button>
      <small>结束计划跟踪，保留成交记录。可以稍后再复盘。</small>
    </div>:plan.reflection&&!editing?<div>
      <ReflectionSummary value={plan.reflection}/>
      <button onClick={()=>edit(true)}>修订复盘</button>
    </div>:<form onSubmit={e=>{e.preventDefault();void save()}}>
      {prompts.map(([key,label,hint])=><label key={key}>{label}
        <textarea required maxLength={2000} rows={3} placeholder={hint} value={draft[key]}
          onChange={e=>change({...draft,[key]:e.target.value})}/>
      </label>)}
      <div className="book-links">
        <button type="submit" disabled={busy||prompts.some(([key])=>!draft[key].trim())}>{busy?'保存中…':'保存复盘'}</button>
        {plan.reflection&&<button type="button" disabled={busy} onClick={()=>{change(plan.reflection!);edit(false)}}>取消</button>}
      </div>
    </form>}
    {error&&<p role="alert" className="review-error">{error}</p>}
  </section>;
}
