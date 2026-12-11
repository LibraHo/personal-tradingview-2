import {browserInstance} from './browserModel';
import {getChartCsrf,secureChart} from './secureChart';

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
type Config={provider:string;url:string;agent:string;has_token:boolean|number};
const modes=['server','local','openclaw'];
const decoder=new TextDecoder();

export function mountAgentSettings(host:HTMLElement,secureUrl:string){
 const wasm=browserInstance() as unknown as Engine;
 const text=(id:number)=>decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.agent_panel_text(id),wasm.agent_panel_len(id)));
 const secure=wasm.agent_panel_open(location.protocol==='https:',secureChart);
 host.innerHTML=text(0);
 const get=<T extends Element>(selector:string)=>host.querySelector<T>(selector)!;
 const form=get<HTMLFormElement>('form'),fieldset=get<HTMLFieldSetElement>('fieldset');
 const fields=get<HTMLElement>('.ai-fields'),description=get<HTMLElement>('.ai-description');
 const controls=[...fields.querySelectorAll('input')], [url,agent,token]=controls;
 const radios=[...form.querySelectorAll<HTMLInputElement>('input[type=radio]')];
 const providers=['openclaw','server','local'];
 const checks=[...form.querySelectorAll('i')].map(slot=>({slot,check:slot.firstElementChild!}));
 const submit=form.querySelector('button')!,notice=get<HTMLElement>('.ai-notice');
 const access=get<HTMLElement>('.ai-access'),loading=get<HTMLElement>('[data-loading]');
 const login=get<HTMLAnchorElement>('[data-login]'),retry=get<HTMLButtonElement>('[data-retry]');
 const links=[login,access.querySelector('a')!],usage=get<HTMLElement>('.ai-usage');
 const group=[access,form,loading,notice,login,retry];
 const body=fields.parentElement!;
 const path=text(15);
 let disposed=false,detail='',status=0;
 let storedProvider='';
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
  radios.forEach((radio,i)=>{
   radio.checked=active===providers[i];
   const {slot,check}=checks[i];
   if(radio.checked){if(check.parentElement!==slot)slot.append(check)}else check.remove();
  });
  const selected=shown(6)?fields:description;
  (shown(6)?description:fields).remove();
  if(selected.parentElement!==body)body.append(selected);
  description.textContent=text(shown(10)?13:14);
  token.placeholder=text(shown(8)?9:10);
  submit.textContent=text(shown(9)?11:12);
  fieldset.disabled=shown(7);
  const code=wasm.agent_panel_notice();
  notice.textContent=code===7?detail:code===4?text(4)+status+'）':text(code||7);
 }
 function config(data:Config,saved:boolean){
  if(disposed)return;
  storedProvider=data.provider;
  wasm.agent_panel_loaded(modes.indexOf(data.provider),!!data.has_token,saved);
  url.value=data.url??'';agent.value=data.agent??'';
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
    body:JSON.stringify(provider==='openclaw'?{provider,url:url.value,agent:agent.value,token:token.value||null}:{provider})});
   const data=await response.json();
   if(!response.ok){failure(1,response.status,false,typeof data.detail==='string'?data.detail:undefined);return}
   token.value='';
   const saved=await fetch(path,{cache:'no-store'});
   if(!saved.ok){failure(2,saved.status,false);return}
   config(await saved.json(),true);
  }catch(error){failure(1,0,error instanceof TypeError,(error as Error).message)}
 }
 radios.forEach((radio,i)=>radio.onchange=()=>{wasm.agent_panel_edit(modes.indexOf(providers[i]));render()});
 controls.forEach(input=>input.oninput=()=>{wasm.agent_panel_edit(wasm.agent_panel_mode());render()});
 form.onsubmit=e=>{e.preventDefault();void save()};
 retry.onclick=()=>{wasm.agent_panel_edit(wasm.agent_panel_mode());render();void load()};
 const setUrl=(value:string)=>{for(const link of links)link.href=value};
 setUrl(secureUrl);
 render();
 if(secure)void load();
 return {setUrl,dispose(){disposed=true;controller?.abort();token.value='';host.replaceChildren()}};
}
