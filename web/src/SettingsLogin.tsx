import {useEffect,useRef} from 'react';
import {mountLoginCard,type LoginAuth,type LoginFields} from './operatorLogin';
import {getChartCsrf,setSettingsSession} from './secureChart';
import {sections,type SettingsTab} from './settingsNavigation';

export function SettingsLogin({tab,finish}:{tab:SettingsTab;finish:(ok:boolean)=>void}){
 const panel=useRef<HTMLDialogElement>(null),card=useRef<HTMLDivElement>(null);
 const done=useRef(finish);done.current=finish;
 useEffect(()=>{
  const dialog=panel.current!,host=card.current!;
  let auth:LoginAuth|null=null,busy=false;
  const request=new AbortController();
  const form=mountLoginCard(host,'',(path,fields)=>void submit(path,fields));
  const back=host.querySelector('a')!;
  back.textContent='取消';back.onclick=e=>{e.preventDefault();if(!busy||!auth)dialog.close()};
  function update(problem=''){
   form.update(auth,busy,problem);
   host.querySelector('h1 + p')!.textContent='登录后继续管理 · '+sections.find(t=>t.id===tab)?.label;
  }
  async function submit(path:string,fields?:LoginFields){
   if(busy)return;
   busy=true;update();
   try{
    const response=await fetch('/api/trade/'+path,{signal:request.signal,cache:'no-store',method:fields?'POST':'GET',
     headers:{'Content-Type':'application/json','X-CSRF-Token':auth?.csrf||getChartCsrf()},
     body:fields?JSON.stringify(fields):undefined});
    const result=await response.json();
    if(request.signal.aborted)return;
    if(!response.ok)throw Error(result.detail||'登录未成功，请重试');
    if(result.authenticated&&result.csrf){
     setSettingsSession(result.csrf);done.current(true);return;
    }
    auth=result;busy=false;update();
    host.querySelector<HTMLInputElement>('input[type=password]')?.focus();
   }catch(e){
    if(!request.signal.aborted){busy=false;form.clear();update(auth?String((e as Error).message):'无法连接登录服务，请关闭后重试');}
   }
  }
  dialog.oncancel=e=>{if(busy&&auth)e.preventDefault()};
  dialog.onclose=()=>done.current(false);
  dialog.showModal();void submit('auth');
  return()=>{request.abort();dialog.onclose=null;dialog.close();form.dispose()};
 },[tab]);
 return <dialog ref={panel} aria-label="登录 NAS Market" className="settings-login trade-login" onKeyDown={e=>e.stopPropagation()}>
  <div ref={card} className="trade-login-card"/>
 </dialog>;
}
