import {useEffect,useRef} from 'react';
import {browserInstance} from './browserModel';
import type {RadarItem} from './MarketRadar';

type View={memory:WebAssembly.Memory;members_input(n:number):number;members_begin():number;members_reply(ticket:number,ok:boolean):boolean;
  members_render(part:number):number;members_size():number;members_state():number};
type Props={board:RadarItem;onClose:()=>void;onEmotion:(board:RadarItem)=>void;onOpen:(stock:RadarItem)=>void;
  onFavorite:(stock:RadarItem)=>void;onScan:(name:string,stocks:RadarItem[])=>void};
export default function MarketMembers(props:Props){
  const root=useRef<HTMLDialogElement>(null),latest=useRef(props);
  latest.current=props;
  const {board}=props;
  useEffect(()=>{
    const dialog=root.current!,core=browserInstance() as unknown as View;
    const encoder=new TextEncoder(),decoder=new TextDecoder();
    const put=(s:string)=>{
      const bytes=encoder.encode(s),ptr=core.members_input(bytes.length);
      new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
    };
    const html=(part:number)=>{
      const ptr=core.members_render(part);
      return decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.members_size()));
    };
    dialog.innerHTML=html(0);
    const title=dialog.querySelector('h3')!,scan=dialog.querySelector<HTMLButtonElement>('[data-scan]')!;
    const message=dialog.querySelector('[data-msg]')!,list=dialog.querySelector('.radar-member-list')!;
    let controller:AbortController|undefined,rows:RadarItem[]=[];
    function render(){
      const state=core.members_state();
      title.textContent=html(1);scan.disabled=!(state&2)||Boolean(state&1);
      message.innerHTML=html(2);list.innerHTML=html(3);list.setAttribute('aria-busy',String(Boolean(state&1)));
    }
    async function load(){
      controller?.abort();
      const active=controller=new AbortController();
      put(board.name);const ticket=core.members_begin();rows=[];render();
      try{
        const url='/api/radar/members?'+new URLSearchParams({symbol:board.symbol});
        async function request(){
          const attempt=new AbortController();
          const cancel=()=>attempt.abort();
          if(active.signal.aborted)cancel();
          active.signal.addEventListener('abort',cancel);
          const timer=setTimeout(cancel,22000);
          try{return await fetch(url,{signal:attempt.signal,cache:'no-store'})}
          finally{clearTimeout(timer);active.signal.removeEventListener('abort',cancel)}
        }
        let res:Response;
        try{res=await request()}catch(e){
          if(active.signal.aborted)return;
          await new Promise(resolve=>setTimeout(resolve,700));
          res=await request();
        }
        if(res.status===401||res.status===403||res.redirected)throw Error('访问会话已过期，请重新登录后重试。');
        if(!res.headers.get('content-type')?.includes('json'))throw Error('网关未返回成分股数据，请检查远程连接并重试。');
        const data=await res.json();
        if(active.signal.aborted)return;
        if(!res.ok)throw Error(data.detail||'数据请求失败');
        put(JSON.stringify(data));if(!core.members_reply(ticket,true))throw Error('数据请求失败');
        rows=data.rows;
      }catch(error){
        if(active.signal.aborted)return;
        put(error instanceof TypeError||error instanceof DOMException?'连接中断或超时，已自动重试。请检查网络后再试。':error instanceof Error?error.message:String(error));core.members_reply(ticket,false);
      }
      render();
    }
    dialog.onclick=event=>{
      const actions=latest.current;
      if(event.target===dialog){actions.onClose();return}
      const b=event.target instanceof Element?event.target.closest('button'):null;
      if(!b)return;
      if(b.hasAttribute('data-close'))return actions.onClose();
      if(b.hasAttribute('data-retry'))return void load();
      if(b.hasAttribute('data-emotion')){actions.onClose();actions.onEmotion(board);return}
      if(b===scan)return actions.onScan(board.name+'成分股',rows);
      const index=b.closest<HTMLElement>('[data-index]')?.dataset.index;
      if(index===undefined)return;
      const stock=rows[Number(index)];
      if(b.hasAttribute('data-open'))actions.onOpen(stock);
      if(b.hasAttribute('data-favorite'))actions.onFavorite(stock);
      if(b.hasAttribute('data-single'))actions.onScan(stock.name,[stock]);
    };
    void load();dialog.showModal();
    return ()=>{controller?.abort();dialog.onclick=null};
  },[board]);
  return <dialog ref={root} className="radar-members-dialog" aria-labelledby="radar-members-title" onCancel={props.onClose} onClose={props.onClose}/>;
}
