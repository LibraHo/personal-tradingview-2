import {browserInstance} from './browserModel';
import {secureSettings,tradingOrigin} from './secureChart';

type Access = {
  memory:WebAssembly.Memory;
  drawing_access_init(secure:boolean):void;
  drawing_access_result(success:boolean,hasToken:boolean):void;
  drawing_access_copied(success:boolean):void;
  drawing_access_toggle():void;
  drawing_access_close():void;
  drawing_access_view():number;
  drawing_access_text(field:number):number;
  drawing_access_length(field:number):number;
};

export function mountDrawingAccess(section:HTMLElement){
  const wasm=browserInstance() as unknown as Access;
  const decoder=new TextDecoder();
  const text=(field:number)=>decoder.decode(new Uint8Array(wasm.memory.buffer,
    wasm.drawing_access_text(field),wasm.drawing_access_length(field)));
  wasm.drawing_access_init(secureSettings);
  // Only static module text is parsed as HTML. Credential and server text use DOM properties.
  section.innerHTML=text(0).trim().replace(/>\s+</g,'><');
  const element=(selector:string)=>section.querySelector<HTMLElement>(selector)!;
  const publicLink=element('[data-public]'),origin=element('[data-origin]'),read=element('[data-read]');
  const credential=element('[data-credential]'),visibility=element('[data-visibility]');
  const copy=element('[data-copy]'),conceal=element('[data-conceal]'),notice=element('[role="status"]');
  const input=credential.querySelector('input')!, footer=section.lastElementChild!;
  publicLink.querySelector('a')!.href=new URL(text(6),tradingOrigin).href;
  origin.querySelector('input')!.value=location.origin;
  let active=true;

  function display(error=''){
    const view=wasm.drawing_access_view();
    const items=[publicLink,origin,read,credential,visibility,copy,conceal,notice];
    const message=error||text(3);
    const enabled=[view===0,view!==0,view===1,view===2,view===2,view===2,view===2,!!message];
    input.type=text(1);
    visibility.textContent=text(2);
    notice.textContent=message;
    // Keep still-mounted controls and the current text selection/focus across updates.
    let next:Element=footer;
    for(let i=items.length-1;i>=0;i--){
      const node=items[i];
      if(!enabled[i]){node.remove();continue}
      if(node.nextElementSibling!==next||node.parentElement!==section)section.insertBefore(node,next);
      next=node;
    }
  }
  display();
  let error='';
  read.onclick=async()=>{
    try{
      const response=await fetch(text(4)),data=await response.json();
      if(!response.ok)throw Error(data.detail||text(5));
      if(!active)return;
      input.value=data.token||'';
      wasm.drawing_access_result(true,!!data.token);
      error='';
    }catch(reason){
      if(!active)return;
      wasm.drawing_access_result(false,false);
      error=String(reason);
    }
    display(error);
  };
  visibility.onclick=()=>{wasm.drawing_access_toggle();display(error)};
  copy.onclick=async()=>{
    let success=true;
    try{await navigator.clipboard.writeText(input.value)}catch{success=false}
    if(active){wasm.drawing_access_copied(success);error='';display()}
  };
  conceal.onclick=()=>{input.value='';wasm.drawing_access_close();error='';display()};
  return ()=>{
    active=false;input.value='';read.onclick=copy.onclick=conceal.onclick=visibility.onclick=null;
    section.replaceChildren();
  };
}
