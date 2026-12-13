import {getChartCsrf,secureSettings} from './secureChart';
import {openDPanelModel,type OpenDView} from './opendPanelModel';

export function mountOpenDPanel(root:HTMLElement,tradingUrl:string,onReady:()=>void){
 const model=openDPanelModel(),template=document.createElement('template');
 template.innerHTML=model.shell;
 const regions=new Map(Array.from(template.content.children,n=>[(n as HTMLElement).dataset.region!,n]));
 const active=regions.get('active')!;
 const el=<T extends Element>(q:string)=>active.querySelector<T>(q)!;
 const form=el<HTMLFormElement>('form');
 let input=el<HTMLInputElement>('input');
 const label=el<HTMLLabelElement>('label'),submit=el<HTMLButtonElement>('[type=submit]');
 const text=el<HTMLElement>('.opend-status strong'),version=el<HTMLElement>('.opend-status span'),status=el<HTMLElement>('.opend-status');
 const image=el<HTMLImageElement>('img'),hint=el('[data-part=no-picture]'),retry=el<HTMLDetailsElement>('details');
 const actions=new Map(Array.from(active.querySelectorAll<HTMLButtonElement>('[data-act]'),n=>[n.dataset.act!,n]));
 const parts=new Map(Array.from(active.querySelectorAll<HTMLElement>('[data-part]'),n=>[n.dataset.part!,n]));
 const success=el('.opend-success');
 const anchors=new Map<Element,Comment>();
 for(const node of [form,image,hint,retry,success,version,...parts.values(),actions.get('request_sms')!,actions.get('request_captcha')!]){
  if(anchors.has(node))continue;
  const anchor=document.createComment('');node.before(anchor);anchors.set(node,anchor);
 }
 const show=(node:Element,visible:boolean)=>{
  if(visible&&!node.parentNode)anchors.get(node)!.after(node);
  if(!visible&&node.parentNode)node.remove();
 };
 // Each region is a fragment. Keep the section's children and CSS hierarchy identical across stages.
 const fragments=new Map(Array.from(regions,([key,region])=>[key,Array.from(region.childNodes)]));
 let mode='',stage='',value='',focusPending=false,disposed=false,timer:number|undefined,view:OpenDView;
 function canSubmit(){submit.disabled=view.busy||!value.trim()||!getChartCsrf()}
 function draw(next:OpenDView,clear:boolean){
  view=next;
  if(clear){value='';input.value=''}
  if(view.mode!==mode){
   mode=view.mode;
   root.replaceChildren(...fragments.get(mode)!);
   if(mode==='active'||mode==='expired')root.setAttribute('aria-label','OpenD 连接与登录');
   else root.removeAttribute('aria-label');
  }
  if(mode==='public'||mode==='expired'){
   const url=new URL(mode==='public'?tradingUrl:location.href);
   if(mode==='public'){url.pathname='/chart';url.search='?settings=connection'}else url.searchParams.set('settings','connection');
   root.querySelector('a')!.href=url.href;return;
  }
  if(mode!=='active')return;
  const ready=view.stage==='ready',changed=stage!==view.stage;
  stage=view.stage;
  show(parts.get('ready-icon')!,ready);show(parts.get('plug-icon')!,!ready);
  status.className='opend-status '+(ready?'is-ready':'');text.textContent=view.title;
  show(version,!!view.version);version.textContent='v'+(view.version??'');
  for(const key of ['message','error','notice'] as const){
   const node=parts.get(key)!;show(node,!!view[key]);node.textContent=view[key]??'';
  }
  const field=view.field;
  show(form,!!field);show(success,ready);
  if(!view.retry)retry.open=false;
  show(retry,!!view.retry);
  for(const btn of actions.values())btn.disabled=view.busy;
  if(!field)return;
  if(changed){
   focusPending=true;
   const replacement=input.cloneNode(false) as HTMLInputElement;
   input.replaceWith(replacement);input=replacement;
  }
  label.textContent=field.label;input.setAttribute('aria-label',field.label);input.type=field.kind;
  input.inputMode=field.mode;input.setAttribute('autocomplete',field.autocomplete);input.maxLength=field.limit;
  input.placeholder=field.hint;input.disabled=view.busy;if(input.value!==value)input.value=value;
  const captcha=stage==='captcha';show(image,captcha&&!!view.picture);show(hint,captcha&&!view.picture);
  if(view.picture){if(image.getAttribute('src')!==view.picture)image.src=view.picture}else image.removeAttribute('src');
  show(actions.get('request_sms')!,stage==='sms');show(actions.get('request_captcha')!,captcha);
  submit.textContent=view.busy?'提交中…':field.button;canSubmit();
  if(focusPending&&!view.busy){input.focus();focusPending=false}
 }
 function event(name:string,data:Record<string,unknown>={}){
  const {view,effects}=model(name,data);
  if(disposed)return {};
  draw(view,!!effects.clear);
  if(effects.stop)window.clearInterval(timer);
  if(effects.ready)onReady();
  return effects;
 }
 async function read(manual=false){
  const {ticket}=event(manual?'refresh':'read');if(ticket===undefined)return;
  try{
   const response=await fetch('/api/trade/opend/status',{cache:'no-store'});
   if(!event('read_response',{ticket,code:response.status}).accept)return;
   const data=await response.json();
   if(!response.ok)throw Error(data.detail||'无法读取连接状态');
   if(event('status',{ticket,data}).captcha){
    const picture=await fetch('/api/trade/opend/captcha',{cache:'no-store'});
    if(event('picture_response',{ticket,code:picture.status}).accept&&picture.ok)
     event('picture',{ticket,data:await picture.json()});
   }
  }catch(error){event('read_error',{ticket,message:error instanceof TypeError?'暂时无法读取 OpenD 状态，正在重试。':error instanceof Error?error.message:'连接检查失败'})}
  finally{event('read_done')}
 }
 async function send(action:string){
  const submitted=value;
  const {accept,revision}=event('send');if(!accept)return;
  try{
   const response=await fetch('/api/trade/opend/input',{method:'POST',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},body:JSON.stringify({action,revision,value:submitted})});
   if(!event('send_response',{code:response.status}).accept)return;
   const data=await response.json();if(!response.ok)throw Error(data.detail||'登录操作未完成');
   event('sent',{action,data});
  }catch(error){event('send_error',{message:error instanceof Error?error.message:'请求失败，请刷新状态后重试'})}
  finally{if(event('send_done').refresh)void read()}
 }
 const abort=new AbortController(),options={signal:abort.signal};
 root.addEventListener('input',e=>{if(e.target===input){value=input.value;canSubmit()}},options);
 form.addEventListener('submit',e=>{e.preventDefault();void send(stage)},options);
 for(const [action,button] of actions)button.addEventListener('click',()=>{
  if(action==='refresh')void read(true);else void send(action);
 },options);
 event('mount',{secure:secureSettings});
 if(secureSettings){
  timer=window.setInterval(()=>{if(!document.hidden)void read()},2000);void read();
 }
 return {setUrl(url:string){tradingUrl=url;if(mode==='public')draw(view,false)},
  dispose(){disposed=true;model('unmount');window.clearInterval(timer);abort.abort();value='';input.value='';root.replaceChildren()}};
}
