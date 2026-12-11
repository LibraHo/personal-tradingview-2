import {useSyncExternalStore} from 'react';

import {depthPreferenceState,DepthAction,DepthEvent,type DepthSettings as Settings} from './depthPanelModel';
const defaults:Settings={enabled:false,amount:100000,qty:0,count:3,cached:false};
const stores=new Map<string,ReturnType<typeof createStore>>();

function createStore(symbol:string){
 const url='/api/settings/depth-'+encodeURIComponent(symbol);
 const key='depth-settings:'+symbol;
 let settings=defaults;
 try{settings={...defaults,...JSON.parse(localStorage.getItem(key)||'{}')}}catch{}
 let snapshot={settings,ready:false,saved:'读取设置…'};
 const listeners=new Set<()=>void>();
 const sync=depthPreferenceState();
 let timer:ReturnType<typeof setTimeout>|undefined;
 function publish(next:Partial<typeof snapshot>){
  snapshot={...snapshot,...next};
  if(next.settings)try{localStorage.setItem(key,JSON.stringify(next.settings))}catch{}
  listeners.forEach(notify=>notify());
 }
 function release(){
  if(!listeners.size&&sync.idle()&&stores.get(symbol)===store)stores.delete(symbol);
 }
 async function read(){
  try{
   const response=await fetch(url);
   if(!response.ok)throw Error();
   const {value}=await response.json();
   sync.event(DepthEvent.ReadOk);
   publish({settings:{...snapshot.settings,...value},ready:true,saved:'设置保存在 NAS'});
  }catch{sync.event(DepthEvent.ReadError);publish({ready:true,saved:'暂用本机设置，NAS 设置读取失败'})}
  finally{release()}
 }
 async function save(){
  if(sync.event(DepthEvent.Save)!==DepthAction.Write)return;
  let ok=false;
  try{
   const response=await fetch(url,{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:snapshot.settings})});
   if(!response.ok)throw Error();
   ok=true;
  }catch{}
  const action=sync.event(ok?DepthEvent.SaveOk:DepthEvent.SaveError);
  if(action===DepthAction.Retry){clearTimeout(timer);void save();return}
  publish({saved:action===DepthAction.Saved?'已保存到 NAS':'NAS 保存失败；本机仍保留设置'});
  release();
 }
 const store={
  getSnapshot:()=>snapshot,
  subscribe(notify:()=>void){
   listeners.add(notify);
   if(sync.event(DepthEvent.Subscribe)===DepthAction.Read)void read();
   return ()=>{listeners.delete(notify);release()};
  },
  patch(update:Partial<Settings>){
   if(sync.event(DepthEvent.Patch)!==DepthAction.Changed)return;
   publish({settings:{...snapshot.settings,...update},saved:'正在保存…'});
   clearTimeout(timer);
   timer=setTimeout(save,600);
  }
 };
 return store;
}

const unavailableSnapshot={settings:defaults,ready:false,saved:''};
const unavailable={
 getSnapshot:()=>unavailableSnapshot,
 subscribe:()=>()=>{},
 patch:(_update:Partial<Settings>)=>{}
};

function storeFor(symbol:string){
 if(!symbol.startsWith('US.'))return unavailable;
 let store=stores.get(symbol);
 if(!store){store=createStore(symbol);stores.set(symbol,store)}
 return store;
}

export function useDepthSettings(symbol:string){
 const store=storeFor(symbol);
 return {...useSyncExternalStore(store.subscribe,store.getSnapshot),patch:store.patch};
}
