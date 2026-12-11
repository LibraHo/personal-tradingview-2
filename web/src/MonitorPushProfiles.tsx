import {useEffect,useState} from 'react';
import {X} from 'lucide-react';
import {scannerApi} from './scannerClient';

type Profile={id:string;name:string;enabled:boolean};

export function usePushProfiles(){
 const [items,setItems]=useState<Profile[]>([]);
 const [loading,setLoading]=useState(true),[error,setError]=useState(''),[attempt,setAttempt]=useState(0);
 useEffect(()=>{
  const controller=new AbortController();
  setLoading(true);setError('');
  scannerApi('push-profiles','GET',undefined,controller.signal).then(data=>{
   if(!controller.signal.aborted)setItems(data.items);
  }).catch(reason=>{if(!controller.signal.aborted)setError(reason.message)})
    .finally(()=>{if(!controller.signal.aborted)setLoading(false)});
  return ()=>controller.abort();
 },[attempt]);
 return {items,loading,error,retry:()=>setAttempt(value=>value+1)};
}
type Profiles=ReturnType<typeof usePushProfiles>;

export function pushSummary(ids:string[]|undefined,profiles:Profiles,count=0){
 if(!ids?.length)return count?'已接入 '+count+' 个推送方案':'仅记录信号';
 if(profiles.loading||profiles.error)return '已选 '+ids.length+' 个推送方案';
 return ids.map(id=>{
  const p=profiles.items.find(item=>item.id===id);
  return p?p.name+(p.enabled?'':'（停用）'):'已删除的方案';
 }).join('、');
}

export function PushProfilePicker({profiles,ids,onChange,disabled=false}:{profiles:Profiles;ids:string[];onChange:(ids:string[])=>void;disabled?:boolean}){
 const available=profiles.items.filter(p=>!ids.includes(p.id));
 return <div className="monitor-push-picker">
  <label>推送方案<select aria-label="推送方案" value="" disabled={disabled||profiles.loading||!!profiles.error||!available.some(p=>p.enabled)} onChange={e=>{if(e.target.value)onChange([...ids,e.target.value])}}>
   <option value="">{profiles.loading?'正在读取…':ids.length?'添加其他方案':'仅记录信号'}</option>
   {available.map(p=><option value={p.id} key={p.id} disabled={!p.enabled}>{p.name}{!p.enabled?'（停用）':''}</option>)}
  </select></label>
  {ids.length>0&&<div className="monitor-push-tags">{ids.map(id=>{
   const p=profiles.items.find(item=>item.id===id),name=p?.name||(profiles.loading?'读取中':'原方案');
   return <button type="button" disabled={disabled} key={id} aria-label={'移除推送方案 '+name} onClick={()=>onChange(ids.filter(item=>item!==id))}>{name}{p&&!p.enabled?'（停用）':''}<X size={13} aria-hidden="true"/></button>;
  })}</div>}
  {profiles.error?<div role="alert">推送方案读取失败 <button type="button" disabled={disabled} onClick={profiles.retry}>重试</button></div>:
    !profiles.loading&&!profiles.items.some(p=>p.enabled)&&<small>请在「设置 → 消息推送」保存并启用推送方案。</small>}
 </div>;
}

export function MonitorPushEditor({profiles,monitor,onClose,onSaved}:{profiles:Profiles;monitor:{id:string;push_channel_ids?:string[]};onClose:()=>void;onSaved:()=>void}){
 const [ids,setIds]=useState<string[]>(()=>monitor.push_channel_ids||[]);
 const [busy,setBusy]=useState(false),[error,setError]=useState('');
 async function save(){
  setBusy(true);setError('');
  try{await scannerApi('monitors/'+monitor.id,'PUT',{push_channel_ids:ids});onSaved();onClose()}
  catch(reason){setError((reason as Error).message)}
  finally{setBusy(false)}
 }
 return <div className="monitor-push-editor">
  <PushProfilePicker profiles={profiles} ids={ids} onChange={setIds} disabled={busy}/>
  <div className="scan-actions"><button type="button" disabled={busy||profiles.loading||!!profiles.error} onClick={()=>void save()}>保存推送</button><button type="button" disabled={busy} onClick={onClose}>取消</button></div>
  {error&&<p role="alert">{error}</p>}
 </div>;
}
