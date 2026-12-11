import {useEffect,useRef,useState} from 'react';
import {Bell,ChevronDown,Plus,Save,Send} from 'lucide-react';
import {getChartCsrf,secureChart} from './secureChart';
import './notification-settings.css';

type Fields={name:string;enabled:boolean;format:string;title_field:string;body_field:string;success_field:string;success_value:string;extra_fields:Record<string,string>;daily_limit:number};
type Profile=Fields&{id:string;has_url:boolean;has_headers:boolean};
type Delivery={id:string;channel_id:string;event_id:string;status:string;attempts:number;created:number;error:string};
type Profiles={channels:Profile[];records:Delivery[]};
const base='/api/trade/notifications';
const deliveryLabels:Record<string,string>={pending:'等待发送',sending:'正在发送',accepted:'接收端已接收',retry:'等待重试',failed:'发送失败',unknown:'结果待核对',cancelled:'已取消'};
const fresh=():Profile=>({id:'',name:'',enabled:true,format:'json',title_field:'title',body_field:'body',success_field:'',success_value:'',extra_fields:{},daily_limit:100,has_url:false,has_headers:false});

async function api<T>(path:string,method='GET',body?:unknown,signal?:AbortSignal):Promise<T>{
 const response=await fetch(base+path,{method,signal,cache:'no-store',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},body:body===undefined?undefined:JSON.stringify(body)});
 if(response.status===401)throw Error('登录已过期。请重新打开安全设置。');
 const data=await response.json();
 if(!response.ok)throw Error(typeof data.detail==='string'?data.detail:'请求失败，请重新读取方案。');
 return data;
}

function parseFields(input:string,label:string){
 let object:unknown;
 try{object=JSON.parse(input)}catch{throw Error(label+'需要填写 JSON 对象。')}
 if(!object||Array.isArray(object)||typeof object!=='object'||Object.values(object).some(v=>typeof v!=='string'))throw Error(label+'的键和值都需要是字符串。');
 return object as Record<string,string>;
}

export default function NotificationSettings({secureUrl}:{secureUrl:string}){
 const secure=location.protocol==='https:'&&secureChart;
 const [data,setData]=useState<Profiles|null>(null),[draft,setDraft]=useState<Profile>(fresh);
 const [url,setUrl]=useState(''),[headers,setHeaders]=useState(''),[extra,setExtra]=useState('{}');
 const [advanced,setAdvanced]=useState(false),[dirty,setDirty]=useState(false),[busy,setBusy]=useState(false);
 const [notice,setNotice]=useState(''),[error,setError]=useState(''),[attempt,setAttempt]=useState(0);
 const [recordsOpen,setRecordsOpen]=useState(false);
 const locked=useRef(false);
 function readProfile(profile:Profile){
  setDraft(profile);setUrl('');setHeaders('');setExtra(JSON.stringify(profile.extra_fields||{},null,2));
  setAdvanced(false);setDirty(false);setError('');setNotice('');
 }
 useEffect(()=>{
  if(!secure)return;
  const controller=new AbortController();
  api<Profiles>('/profiles','GET',undefined,controller.signal).then(next=>{
   if(controller.signal.aborted)return;
   setData(next);readProfile(next.channels[0]||fresh());
  }).catch(reason=>{if(!controller.signal.aborted)setError(reason.message)});
  return ()=>controller.abort();
 },[secure,attempt]);
 function select(profile:Profile){
  if(dirty&&!window.confirm('放弃当前方案尚未保存的修改？'))return;
  readProfile(profile);
 }
 function patch(fields:Partial<Fields>){setDraft(old=>({...old,...fields}));setDirty(true);setNotice('')}
 async function run(action:()=>Promise<void>){
  if(locked.current)return;locked.current=true;setBusy(true);setError('');setNotice('');
  try{await action()}catch(e){setError(e instanceof Error?e.message:'操作失败，请重试')}
  finally{locked.current=false;setBusy(false)}
 }
 async function save(){
  const {name,enabled,format,title_field,body_field,success_field,success_value,daily_limit}=draft;
  const payload={name:name.trim(),enabled,format,title_field,body_field,success_field,success_value,daily_limit,
   url:url.trim()||null,headers:headers.trim()?parseFields(headers,'请求头'):null,extra_fields:parseFields(extra.trim()||'{}','附加字段')};
  const saved=await api<Profile>('/channels'+(draft.id?'/'+draft.id:''),draft.id?'PUT':'POST',payload);
  setData(old=>old&&({...old,channels:[saved,...old.channels.filter(p=>p.id!==saved.id)]}));
  readProfile(saved);setNotice('已保存「'+saved.name+'」。在监控任务中选择此方案即可使用。');
 }
 async function refreshDeliveries(){
  const next=await api<Profiles>('/profiles');
  setData(old=>old&&({...old,records:next.records}));
 }
 async function test(){
  await api('/channels/'+draft.id+'/test','POST',{});
  setNotice('测试消息已排队。请在投递记录中查看回执。');setRecordsOpen(true);
  await refreshDeliveries();
 }
 async function remove(){
  await api('/channels/'+draft.id,'DELETE');
  if(!data)return;
  const remaining=data.channels.filter(p=>p.id!==draft.id);
  setData({...data,channels:remaining});readProfile(remaining[0]||fresh());setNotice('方案已删除。');
 }
 const visibleRecords=data?.records.filter(r=>!draft.id||r.channel_id===draft.id)||[];
 return <section className="notification-settings" aria-label="推送方案">
  <header className="notify-heading"><div className="notify-icon"><Bell size={19}/></div><div><h3>推送方案</h3><p>保存接收地址和发送格式，在个股或后台监控中选择方案。</p></div></header>
  {!secure?<div className="notify-login"><p>登录 HTTPS 看盘页后，可以读取和编辑已保存的推送方案。</p><a className="notify-primary" href={secureUrl}>打开 HTTPS 通知设置</a></div>:
   !data?<div role="status">{error?<>{error} <button onClick={()=>{setError('');setAttempt(n=>n+1)}}>重新读取</button> <a href={secureUrl}>重新登录</a></>:'正在读取推送方案…'}</div>:
   <>
    <div className="notify-library">
     <label>读取方案<select disabled={busy||!data.channels.length} value={draft.id} onChange={e=>{const profile=data.channels.find(c=>c.id===e.target.value);if(profile)select(profile)}}>
      {!draft.id&&<option value="">{data.channels.length?'新方案草稿':'暂无已保存方案'}</option>}
      {data.channels.map(c=><option key={c.id} value={c.id}>{c.name}{c.enabled?'':'（已停用）'}</option>)}
     </select></label>
     <button type="button" disabled={busy||(!draft.id&&!dirty)} onClick={()=>select(fresh())}><Plus size={14}/>新建方案</button>
    </div>
    <form className="notify-form" onSubmit={e=>{e.preventDefault();void run(save)}}>
     <fieldset disabled={busy}>
      <div className="notify-form-title"><h4>{draft.id?'方案配置':'新建推送方案'}</h4>
       <label className="notify-enable"><input type="checkbox" checked={draft.enabled} onChange={e=>patch({enabled:e.target.checked})}/>启用方案</label>
      </div>
      <label className="notify-field">方案名称<input required maxLength={80} placeholder="例如：手机行情提醒" value={draft.name} onChange={e=>patch({name:e.target.value})}/></label>
      <label className="notify-field">接收地址<input required={!draft.has_url} type="url" autoComplete="off" spellCheck={false} maxLength={4096} placeholder={draft.has_url?'已保存地址，留空沿用':'粘贴接收服务提供的完整 HTTP / HTTPS 地址'} value={url} onChange={e=>{setUrl(e.target.value);setDirty(true)}}/></label>
      {url.trim()&&draft.has_headers&&<p className="notify-hint">更换地址时，请在高级设置重新填写请求头，或输入 {} 清空。</p>}
      <details className="notify-advanced" open={advanced} onToggle={e=>setAdvanced(e.currentTarget.open)}>
       <summary><ChevronDown size={15}/>高级设置 <small>请求格式、鉴权与限额</small></summary>
       <div className="notify-fields">
        <label>请求格式<select value={draft.format} onChange={e=>patch({format:e.target.value})}><option value="json">JSON</option><option value="form">表单（URL 编码）</option></select></label>
        <label>每日请求上限<input required type="number" min={1} max={1000} value={draft.daily_limit} onChange={e=>patch({daily_limit:Number(e.target.value)})}/></label>
        <label>标题字段名<input required value={draft.title_field} onChange={e=>patch({title_field:e.target.value})}/></label>
        <label>正文字段名<input required value={draft.body_field} onChange={e=>patch({body_field:e.target.value})}/></label>
        <label>请求头（JSON 对象）<textarea rows={2} autoComplete="off" spellCheck={false} placeholder={draft.has_headers?'已保存，留空沿用':'例如 {"Authorization":"Bearer …"}'} value={headers} onChange={e=>{setHeaders(e.target.value);setDirty(true)}}/></label>
        <label>附加字段（JSON 对象）<textarea rows={2} spellCheck={false} value={extra} onChange={e=>{setExtra(e.target.value);setDirty(true)}}/></label>
        <label>响应成功字段<input placeholder="可选，例如 code" value={draft.success_field} onChange={e=>patch({success_field:e.target.value})}/></label>
        <label>成功值<input placeholder="例如 0" value={draft.success_value} onChange={e=>patch({success_value:e.target.value})}/></label>
       </div>
       {draft.id&&<button type="button" className="notify-delete" onClick={()=>{if(window.confirm('删除此方案并取消其待发消息？'))void run(remove)}}>删除此方案</button>}
      </details>
      <div className="notify-actions"><button className="notify-primary" type="submit"><Save size={14}/>{busy?'处理中…':'保存方案'}</button>
       {draft.id&&<button type="button" disabled={dirty} title={dirty?'请先保存修改':'使用已保存的方案发送一条测试消息'} onClick={()=>void run(test)}><Send size={14}/>发送测试消息</button>}
      </div>
     </fieldset>
    </form>
    {notice&&<p className="notify-notice" role="status">{notice}</p>}{error&&<p className="notify-error" role="alert">{error}</p>}
    <details className="notify-history" open={recordsOpen} onToggle={e=>setRecordsOpen(e.currentTarget.open)}>
     <summary><ChevronDown size={15}/>{draft.id?'该方案的投递记录':'最近投递记录'}</summary>
     <button disabled={busy} type="button" onClick={()=>void run(refreshDeliveries)}>刷新记录</button>
     {visibleRecords.length?visibleRecords.map(r=><article key={r.id}><strong>{deliveryLabels[r.status]||r.status}</strong> · {r.event_id.startsWith('test:')?'测试消息':r.event_id.startsWith('started:')?'盯盘开始通知':'监控提醒'}<small>{new Date(r.created*1000).toLocaleString('zh-CN')} · 已请求 {r.attempts} 次</small>{r.error&&<span>{r.error}</span>}</article>):<p>暂无投递记录。</p>}
    </details>
   </>}
 </section>;
}
