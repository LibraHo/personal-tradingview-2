import {toggleVote} from './indicatorParameterModel';
import {useState} from 'react';
import {sixPulseRows} from './sixpulse';
import {signalSettings,usesMotionVotes} from './sixpulseSignals';
import './sixpulse.css';
export default function SixPulseSignalParameters({params,onChange}:{params:string;onChange:(s:string)=>void}){
 const [issue,setIssue]=useState('');let input:Record<string,unknown>={};try{input=JSON.parse(params)||{}}catch{}
 let cfg;try{cfg=signalSettings(input)}catch{cfg=signalSettings({})}
 const patch=(next:Record<string,unknown>)=>{try{const merged={...input,...next};signalSettings(merged);onChange(JSON.stringify(merged));setIssue('')}catch(e){setIssue(String(e).replace(/^Error: /,''))}};
 const toggle=(name:string)=>{
  const action=toggleVote(cfg,name);
  if('error' in action){setIssue(action.error);return}
  patch(action.value);
 };
 const motion=usesMotionVotes(input);
 const long=motion?'多票':'红',short=motion?'空票':'绿';
 return <div className="indicator-parameters">
  <strong>上下车提示规则</strong>
  <label>计票方式
   <select aria-label="六脉主图计票方式" value={motion?'motion':'color'} onChange={e=>patch({voteMode:e.target.value})}>
    <option value="color">红绿计票（默认）</option>
    <option value="motion">动量计票</option>
   </select>
  </label>
  {motion?<div className="sixpulse-level-control">
   <span>多票　红势维持或增强，或绿势减弱</span>
   <span>空票　绿势维持或增强，或红势减弱</span>
   <small>默认显示下，红 ● 和绿 ○ 算多票，绿 ● 和红 ○ 算空票。反转圆点样式不改变计票。主副图周期参数相同时，动量判断一致。</small>
  </div>:<small>红色算多票，绿色算空票。圆点空实不影响计票。</small>}
  <strong>参与计票的指标</strong>
  <div className="sixpulse-votes">{sixPulseRows.map(name=><label key={name}>
   <input type="checkbox" aria-label={`六脉主图 参与 ${name}`} checked={cfg.enabled.includes(name)} onChange={()=>toggle(name)}/>{name}
  </label>)}</div>
  <div className="parameter-grid">
  {([['enterReds',motion?'上车至少几张多票':'上车至少几红',cfg.enter],['exitGreens',motion?'下车至少几张空票':'下车至少几绿',cfg.leave]] as const).map(([key,label,value])=><label key={key}>{label}<input type="number" aria-label={label} key={`${key}:${value}:${cfg.enabled.length}`} min={1} max={cfg.enabled.length} step={1} defaultValue={value} onBlur={e=>{if(!e.target.value){setIssue('请输入门槛');return}patch({[key]:Number(e.target.value)})}}/></label>)}
  <label>确认方式<select aria-label="六脉主图确认方式" value={String(cfg.confirm)} onChange={e=>patch({confirm:e.target.value})}><option value="next_bar">下一根出现后确认</option><option value="live">盘中实时（可能变化）</option></select></label></div>
  <small>共 {cfg.enabled.length} 项参与。达到 {cfg.enter} {long}时标记上车，上车后达到 {cfg.leave} {short}时标记下车。交替提示，不重复标记，不会下单。</small>
  {issue&&<div role="alert" className="side-error">{issue}</div>}
  <div className="sixpulse-level-control">
   <label><input type="checkbox" aria-label="六脉主图 显示转色价位" checked={input.showLevels!==false} onChange={e=>patch({showLevels:e.target.checked})}/>显示当前 K 线转色价位</label>
   <small>短横线只显示各项转红或转绿的试算价格，六红、三绿边界加粗。动量计票时，箭头可在转色前出现。</small>
  </div>
 </div>;
}
