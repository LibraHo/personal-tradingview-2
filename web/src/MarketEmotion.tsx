import {useEffect,useRef} from 'react';
import {browserInstance} from './browserModel';
import type {RadarItem} from './MarketRadar';

type View={memory:WebAssembly.Memory;emotion_input(len:number):number;emotion_begin(cn:boolean):number;emotion_label(selected:boolean):void;
  emotion_reply(ticket:number,success:boolean):boolean;emotion_ptr(heading:boolean):number;emotion_size(heading:boolean):number};

const encoder=new TextEncoder(),decoder=new TextDecoder();
function write(core:View,value:string){
  const bytes=encoder.encode(value),ptr=core.emotion_input(bytes.length);
  new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
}
function html(core:View,heading:boolean){
  return decoder.decode(new Uint8Array(core.memory.buffer,core.emotion_ptr(heading),core.emotion_size(heading)));
}

export default function MarketEmotion({market,board,refresh,clear}:{market:string;board:RadarItem|null;refresh:number;clear:()=>void}){
  const engine=useRef<View|null>(null),header=useRef<HTMLDivElement>(null),body=useRef<HTMLDivElement>(null);
  const symbol=board?.symbol||'',name=board?.name||'';
  function view(){return engine.current??=browserInstance() as unknown as View}
  useEffect(()=>{
    const core=view();
    write(core,name);core.emotion_label(Boolean(symbol));
    const title=header.current!,hadFocus=title.contains(document.activeElement);
    title.innerHTML=html(core,true);
    if(hadFocus)title.querySelector('button')?.focus({preventScroll:true});
  },[name,symbol]);
  useEffect(()=>{
    const core=view(),request=new AbortController(),ticket=core.emotion_begin(market==='CN');
    body.current!.innerHTML=html(core,false);
    async function load(){
      try{
        const res=await fetch('/api/radar/emotion?'+new URLSearchParams({market,symbol}),{signal:request.signal});
        const data=await res.json();
        if(request.signal.aborted)return;
        if(!res.ok)throw Error(data.detail||'数据请求失败');
        write(core,JSON.stringify({...data,updatedText:new Date(data.updated*1000).toLocaleString()}));
        if(!core.emotion_reply(ticket,true))throw Error('数据请求失败');
      }catch(error){
        if(request.signal.aborted)return;
        write(core,error instanceof Error?error.message:String(error));core.emotion_reply(ticket,false);
      }
      body.current!.innerHTML=html(core,false);
    }
    void load();return ()=>request.abort();
  },[market,symbol,refresh]);
  return <><div className="radar-toolbar" ref={header} onClick={e=>{if(e.target instanceof Element&&e.target.closest('button'))clear()}}/>
    <div ref={body} style={{display:'contents'}}/></>;
}
