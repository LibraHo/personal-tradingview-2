import {browserInstance} from './browserModel';
import {getChartCsrf,secureSettings} from './secureChart';

type Engine = {
 memory:WebAssembly.Memory;
 agent_panel_open(https:boolean,chart:boolean):boolean;
 agent_panel_edit(mode:number):void;
 agent_panel_save():boolean;
 agent_panel_loaded(mode:number,hasToken:boolean,saved:boolean):void;
 agent_panel_failure(stage:number,status:number,network:boolean,detail:boolean):void;
 agent_panel_view():number;
 agent_panel_mode():number;
 agent_panel_notice():number;
 agent_panel_text(id:number):number;
 agent_panel_len(id:number):number;
};
type Profile={url:string;agent:string;has_token:boolean|number};
type Config=Profile&{provider:string;profiles?:Record<string,Profile>};
type Channel={id:string;name:string;group:string;url:string;models:string;protocol:string};
export const channels=()=>{const w=browserInstance() as unknown as Engine;
 return JSON.parse(decoder.decode(new Uint8Array(w.memory.buffer,w.agent_panel_text(16),w.agent_panel_len(16)))) as Channel[];
};
const decoder=new TextDecoder();

export function mountAgentSettings(host:HTMLElement,secureUrl:string){
 const wasm=browserInstance() as unknown as Engine;
 const text=(id:number)=>decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.agent_panel_text(id),wasm.agent_panel_len(id)));
 const secure=wasm.agent_panel_open(location.protocol==='https:',secureSettings);
 host.innerHTML=text(0);
 const get=<T extends Element>(selector:string)=>host.querySelector<T>(selector)!;
 const form=get<HTMLFormElement>('form'),fieldset=get<HTMLFieldSetElement>('fieldset');
 const fields=get<HTMLElement>('.ai-fields'),description=get<HTMLElement>('.ai-description');
 const controls=[...fields.querySelectorAll('input')], [url,agent,token]=controls;
 const presets=channels(),modes=presets.map(p=>p.id);
 const picker=get<HTMLSelectElement>('select[name=ai-provider]');
 const hint=get<HTMLElement>('.ai-protocol');
 for(const category of ['Agent 网关','OpenAI 兼容接口','Anthropic Messages','运行方式']){
  const group=document.createElement('optgroup');group.label=category;
  for(const preset of presets.filter(p=>p.group===category))group.append(new Option(preset.name,preset.id));
  picker.append(group);
 }
 const submit=form.querySelector('button')!,notice=get<HTMLElement>('.ai-notice');
 const access=get<HTMLElement>('.ai-access'),loading=get<HTMLElement>('[data-loading]');
 const login=get<HTMLAnchorElement>('[data-login]'),retry=get<HTMLButtonElement>('[data-retry]');
 const links=[login,access.querySelector('a')!],usage=get<HTMLElement>('.ai-usage');
 const group=[access,form,loading,notice,login,retry];
 const body=fields.parentElement!;
 const path=text(15);
 let disposed=false,detail='',status=0;
 let storedProvider='';
 let profiles:Record<string,Profile>={};
 function select(provider:string){
  const preset=presets.find(p=>p.id===provider)??presets[0];
  const cloud=['chat','messages'].includes(preset.protocol);
  const profile=profiles[provider];
  token.value='';
  token.required=!profile?.has_token;
  url.readOnly=!!preset.url;
  url.value=preset.url||profile?.url||'';
  url.placeholder=provider==='openclaw'?'http://openclaw-gateway:18789':provider==='hermes'?'http://hermes:8642/v1':provider==='openwebui'?'http://open-webui:8080/api':'https://example.com/v1';
  const choices=preset.models?preset.models.split(','):[];
  agent.value=profile?.agent||choices[0]||'';
  agent.required=cloud;
  agent.placeholder=cloud?'输入模型 ID':'留空使用默认 Agent';
  hint.textContent=!preset.protocol?'':provider==='openclaw'?'Agent 网关 · OpenClaw 会使用指定的 Agent ID。':
    (preset.protocol==='messages'?'Anthropic Messages':'OpenAI Chat Completions')+
    (preset.url?' · 可修改模型 ID。':' · 填写包含版本路径的基础地址，无需附加具体请求路径。');
  if(provider==='openai_agents')hint.textContent='填写自己部署的 Agents SDK 服务地址。该服务需提供 Chat Completions 接口。直连 OpenAI 模型请选择 OpenAI。';
  if(provider==='hermes')hint.textContent='使用 Hermes API Server 地址，例如 http://hermes:8642/v1。请将主机名换成 NAS 可访问的地址。';
  if(provider==='openwebui')hint.textContent='填写 Open WebUI 的 /api 地址和该实例中的模型 ID。';
  hint.hidden=!preset.protocol;
  const list=fields.querySelector('datalist')!;
  list.replaceChildren(...choices.map(value=>new Option(value,value)));
  if(cloud)agent.setAttribute('list',list.id);else agent.removeAttribute('list');
  url.parentElement!.firstChild!.textContent=preset.url?'官方接口':cloud?'接口基础地址':'网关地址';
  agent.parentElement!.firstChild!.textContent=cloud?'模型 ID':'Agent ID';
  token.parentElement!.firstChild!.textContent=cloud?'API Key':'网关凭证';
 }
 let controller:AbortController|undefined;
 function render(){
  if(disposed)return;
  const view=wasm.agent_panel_view(),shown=(bit:number)=>!!(view&(1<<bit));
  // Retain input nodes and the current selection while the form is being edited.
  let anchor:Element=usage;
  for(let i=group.length-1;i>=0;i--){
   const node=group[i];
   if(shown(i)){if(node.nextElementSibling!==anchor||node.parentElement!==host)host.insertBefore(node,anchor);anchor=node}
   else node.remove();
  }
  const active=modes[wasm.agent_panel_mode()];
  picker.value=active;
  const selected=shown(6)?fields:description;
  (shown(6)?description:fields).remove();
  if(selected.parentElement!==body)body.append(selected);
  description.textContent=text(shown(10)?13:14);
  const sameTarget=profiles[active]?.url===url.value.trim().replace(/\/+$/,'');
  const reuse=sameTarget&&profiles[active]?.has_token;
  token.required=!reuse;
  token.placeholder=reuse?(active==='openclaw'?text(9):'已配置 · 留空沿用当前通道密钥'):(active==='openclaw'?text(10):'输入 API Key');
  submit.textContent=text(shown(9)?11:12);
  fieldset.disabled=shown(7);
  const code=wasm.agent_panel_notice();
  notice.textContent=code===7?detail:code===4?text(4)+status+'）':text(code||7);
 }
 function config(data:Config,saved:boolean){
  if(disposed)return;
  storedProvider=data.provider;
  wasm.agent_panel_loaded(modes.indexOf(data.provider),!!data.has_token,saved);
  profiles=data.profiles??{openclaw:data};
  for(const option of picker.options){
   const name=presets.find(p=>p.id===option.value)!.name;
   option.textContent=name+(option.value===data.provider?' · 使用中':profiles[option.value]?.has_token?' · 已配置':'');
  }
  select(data.provider);
  render();
 }
 function failure(stage:number,code:number,network:boolean,message?:string){
  if(disposed)return;
  status=code;detail=message??'';
  wasm.agent_panel_failure(stage,code,network,typeof message==='string');
  render();
 }
 async function load(){
  controller?.abort();
  const request=new AbortController();controller=request;
  try{
   const response=await fetch(path,{signal:request.signal,cache:'no-store'});
   if(request.signal.aborted)return;
   if(!response.ok){failure(0,response.status,false);return}
   const data=await response.json();
   if(!request.signal.aborted)config(data,false);
  }catch(error){if(!request.signal.aborted)failure(0,0,error instanceof TypeError,(error as Error).message)}
 }
 async function save(){
  if(!wasm.agent_panel_save())return;
  render();
  const provider=modes[wasm.agent_panel_mode()]??storedProvider;
  try{
   const response=await fetch(path,{method:'PUT',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},
    body:JSON.stringify(modes.indexOf(provider)>=2?{provider,url:url.value,agent:agent.value,token:token.value||null}:{provider})});
   const data=await response.json();
   if(!response.ok){failure(1,response.status,false,typeof data.detail==='string'?data.detail:undefined);return}
   token.value='';
   const saved=await fetch(path,{cache:'no-store'});
   if(!saved.ok){failure(2,saved.status,false);return}
   config(await saved.json(),true);
  }catch(error){failure(1,0,error instanceof TypeError,(error as Error).message)}
 }
 picker.onchange=()=>{wasm.agent_panel_edit(modes.indexOf(picker.value));select(picker.value);render()};
 controls.forEach(input=>input.oninput=()=>{wasm.agent_panel_edit(wasm.agent_panel_mode());render()});
 form.onsubmit=e=>{e.preventDefault();void save()};
 retry.onclick=()=>{wasm.agent_panel_edit(wasm.agent_panel_mode());render();void load()};
 const setUrl=(value:string)=>{for(const link of links)link.href=value};
 setUrl(secureUrl);
 render();
 if(secure)void load();
 return {setUrl,dispose(){disposed=true;controller?.abort();token.value='';host.replaceChildren()}};
}
