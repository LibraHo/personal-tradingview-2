import {browserInstance} from './browserModel';
import {secureSettings,getChartCsrf} from './secureChart';

type Engine={
 memory:WebAssembly.Memory;notify_panel_input(n:number):number;notify_panel_step(n:number):number;notify_panel_len():number;
 notify_panel_template():number;notify_panel_template_len():number;notify_panel_clear():void;
};
type Profile={id:string;name:string;enabled:boolean;format:string;title_field:string;body_field:string;success_field:string;
 success_value:string;daily_limit:number;has_url:boolean;has_headers:boolean};
type Receipt={id:string;label:string;kind:string;created:number;attempts:number;error:string};
type Command={path:string;method:string;body:string|null};
type View={stage:string;revision:number;dirty:boolean;busy:boolean;notice:string;error:string;history:boolean;saved:boolean;
 has_headers:boolean;no_profiles:boolean;request:Command|null;draft?:Profile;extra?:string;choices?:[string,string][];records?:Receipt[]};

const encoder=new TextEncoder(),decoder=new TextDecoder();
const fieldNames=['name','format','title_field','body_field','success_field','success_value','daily_limit'] as const;

export function mountNotificationSettings(host:HTMLElement,secureUrl:string){
 const wasm=browserInstance() as unknown as Engine;
 const read=(ptr:number,len:number)=>decoder.decode(new Uint8Array(wasm.memory.buffer,ptr,len));
 host.innerHTML=read(wasm.notify_panel_template(),wasm.notify_panel_template_len());
 const el=<T extends Element>(q:string)=>host.querySelector<T>(q)!;
 const form=el<HTMLFormElement>('form'),fieldset=el<HTMLFieldSetElement>('fieldset'),profile=el<HTMLSelectElement>('[data-name=profile]');
 const input=(name:string)=>form.elements.namedItem(name) as HTMLInputElement;
 const loading=el<HTMLElement>('[data-region=loading]'),advanced=el<HTMLDetailsElement>('.notify-advanced'),history=el<HTMLDetailsElement>('.notify-history');
 const title=el<HTMLElement>('h4'),submit=el<HTMLElement>('button[type=submit] span'),heading=history.querySelector('summary span')!;
 const btn=(action:string)=>el<HTMLButtonElement>('[data-action='+action+']');
 const test=btn('test'),remove=btn('remove'),reload=btn('reload'),add=btn('new'),refresh=btn('refresh');
 const hint=el<HTMLElement>('.notify-hint'),notice=el<HTMLElement>('.notify-notice'),error=el<HTMLElement>('.notify-error');
 const empty=history.querySelector('p')!,links=[...host.querySelectorAll('a')],login=loading.querySelector('a')!;
 const loadingText=loading.firstChild as Text;loadingText.after(document.createTextNode(' '));
 const delivery=input('delivery'),mail=el<HTMLElement>('.notify-mail');
 const smtpNames=['host','port','sender','recipient','password'];
 const smtp=(key:string)=>input('smtp_'+key);
 function transport(saved:boolean){
  const email=delivery.value==='email';
  delivery.disabled=saved;
  mail.hidden=!email;
  advanced.hidden=email;
  input('url').parentElement!.hidden=email;
  input('url').disabled=email;
  for(const item of advanced.querySelectorAll<HTMLInputElement>('input,select,textarea'))item.disabled=email;
  for(const key of smtpNames){
   smtp(key).disabled=!email;
   smtp(key).required=email&&!saved;
  }
  smtp('port').querySelector('option')!.hidden=!saved;
 }
 const stageNodes=[...host.querySelectorAll<HTMLElement>('[data-region]')];
 // Detach inactive pieces at a stable marker. Existing inputs retain their DOM identity while typing.
 const anchors=new Map<Node,Comment>();
 for(const node of [...stageNodes,hint,notice,error,test,remove,reload,login,empty]){
  const anchor=document.createComment('');
  node.before(anchor); anchors.set(node,anchor);
 }
 const show=(node:Element,on:boolean)=>{
  if(on&&!node.parentNode)anchors.get(node)!.after(node);
  if(!on&&node.parentNode)node.remove();
 };
 const abort=new AbortController();
 let view:View,revision=-1,disposed=false,activeProfile='';
 function draw(received:View){
  view=received;
  for(const n of stageNodes)show(n,n.dataset.region===view.stage);
  const editor=view.stage==='editor';
  if(view.stage==='loading'){
   loadingText.textContent=view.error||'正在读取推送方案…';
   show(reload,!!view.error);show(login,!!view.error);
  }
  if(editor&&view.draft&&view.revision!==revision){
   const draft=view.draft;
   for(const name of fieldNames)input(name).value=String(draft[name]);
   input('enabled').checked=draft.enabled;input('url').value='';input('headers').value='';
   input('extra_fields').value=view.extra??'{}';advanced.open=false;
   delivery.value=draft.format==='email'?'email':'webhook';
   for(const key of smtpNames)smtp(key).value='';
   const saved=!!draft.id;
   if(!saved)smtp('port').value='465';
   if(saved&&draft.format==='email'){
    for(const key of ['host','sender','recipient','password'])smtp(key).placeholder='已保存 · 留空沿用';
   }else{
    smtp('host').placeholder='smtp.example.com';smtp('sender').placeholder='用作 SMTP 登录账号';
    smtp('password').placeholder='由邮箱服务商提供';smtp('recipient').placeholder='每个方案一个收件邮箱';
   }
   transport(saved);
   input('url').required=!draft.has_url;
   input('url').placeholder=draft.has_url?'已保存地址，留空沿用':'粘贴接收服务提供的完整 HTTP / HTTPS 地址';
   input('headers').placeholder=draft.has_headers?'已保存，留空沿用':'例如 {"Authorization":"Bearer …"}';
   profile.replaceChildren();
   if(!draft.id)profile.add(new Option(view.no_profiles?'暂无已保存方案':'新方案草稿',''));
   for(const [id,label] of view.choices??[])profile.add(new Option(label,id));
   profile.value=draft.id;activeProfile=draft.id;revision=view.revision;
  }
  if(editor){
   title.textContent=view.saved?'方案配置':'新建推送方案';heading.textContent=view.saved?'该方案的投递记录':'最近投递记录';
   submit.textContent=view.busy?'处理中…':'保存方案';fieldset.disabled=view.busy;
   add.disabled=view.busy||(!view.saved&&!view.dirty);profile.disabled=view.busy||view.no_profiles;refresh.disabled=view.busy;
   test.disabled=view.dirty;test.title=view.dirty?'请先保存修改':'使用已保存的方案发送一条测试消息';
   show(test,view.saved);show(remove,view.saved);show(hint,!!input('url').value.trim()&&view.has_headers);
   if(history.open!==view.history)history.open=view.history;
   if(view.records){
    for(const article of history.querySelectorAll('article'))article.remove();
    show(empty,!view.records.length);
    for(const r of view.records){
     const article=document.createElement('article'),strong=document.createElement('strong'),small=document.createElement('small');
     strong.textContent=r.label;small.textContent=new Date(r.created*1000).toLocaleString('zh-CN')+' · 已请求 '+r.attempts+' 次';
     article.append(strong,' · '+r.kind,small);
     if(r.error){const reason=document.createElement('span');reason.textContent=r.error;article.append(reason)}
     history.append(article);
    }
   }
  }
  notice.textContent=view.notice;error.textContent=view.error;show(notice,editor&&!!view.notice);show(error,editor&&!!view.error);
 }
 function step(action:string,data=''){
  const tag=encoder.encode(action),body=encoder.encode(data);
  const ptr=wasm.notify_panel_input(tag.length+body.length),buffer=new Uint8Array(wasm.memory.buffer,ptr,tag.length+body.length);
  buffer.set(tag);buffer.set(body,tag.length);
  const reply=wasm.notify_panel_step(tag.length),next:View=JSON.parse(read(reply,wasm.notify_panel_len()));
  wasm.notify_panel_clear();draw(next);return next.request;
 }
 async function send(request:Command,success:string){
  try{
   const res=await fetch(request.path,{method:request.method,signal:abort.signal,cache:'no-store',
    headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},...(request.body!==null?{body:request.body}:{})});
   if(disposed)return;
   if(res.status===401)throw Error('登录已过期。请重新打开安全设置。');
   const data=await res.json();
   if(disposed)return;
   if(!res.ok)throw Error(typeof data.detail==='string'?data.detail:'请求失败，请重新读取方案。');
   const next=step(success,JSON.stringify(data));
   if(next)await send(next,'records');
  }catch(e){if(!disposed)step('failure',e instanceof Error?e.message:'操作失败，请重试')}
 }
 const request=(action:string,success:string,body='')=>{const next=step(action,body);if(next)void send(next,success)};
 const choose=(id:string)=>{
  if(view.dirty&&!window.confirm('放弃当前方案尚未保存的修改？'))return false;
  step('select',id);return true;
 };
 profile.onchange=()=>{if(!choose(profile.value))profile.value=activeProfile};
 add.onclick=()=>choose('');
 reload.onclick=()=>request('reload','loaded');
 form.oninput=e=>{const target=e.target as HTMLInputElement;if(target.type==='number'&&target.value==='')target.value='0';if(target.name&&target.type!=='checkbox'&&target.tagName!=='SELECT')
   step(['url','headers','extra_fields'].includes(target.name)?'secret':'edit')};
 form.onchange=e=>{const target=e.target as HTMLInputElement;if(target===delivery)transport(view.saved);if(target.type==='checkbox'||target.tagName==='SELECT')step('edit')};
 form.onsubmit=e=>{
  e.preventDefault();
  const fields=Object.fromEntries(fieldNames.map(n=>[n,n==='daily_limit'?Number(input(n).value):input(n).value]));
  if(delivery.value==='email'){
   const smtp=Object.fromEntries(smtpNames.map(k=>[k,input('smtp_'+k).value]));
   request('save','saved',JSON.stringify({...fields,enabled:input('enabled').checked,format:'email',smtp,
    title_field:'title',body_field:'body',success_field:'',success_value:'',url:'',headers:'',extra_fields:''}));
   return;
  }
  request('save','saved',JSON.stringify({...fields,enabled:input('enabled').checked,url:input('url').value,
   headers:input('headers').value,extra_fields:input('extra_fields').value}));
 };
 test.onclick=()=>request('test','tested');remove.onclick=()=>{if(window.confirm('删除此方案并取消其待发消息？'))request('remove','removed')};
 refresh.onclick=()=>request('refresh','records');
 history.ontoggle=()=>{if(!disposed&&view.stage==='editor'&&view.history!==history.open)step('history',String(history.open))};
 const setUrl=(url:string)=>{for(const a of links)a.href=url};
 setUrl(secureUrl);request(location.protocol==='https:'&&secureSettings?'secure':'public','loaded');
 return {setUrl,dispose(){disposed=true;abort.abort();for(const key of smtpNames)smtp(key).value='';input('url').value='';input('headers').value='';host.replaceChildren()}};
}
