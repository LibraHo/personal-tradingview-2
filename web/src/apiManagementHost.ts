import {browserInstance} from './browserModel';
import {mountDrawingAccess} from './drawingAccess';
import {secureSettings,tradingOrigin,missingGateway,gatewayNotice} from './secureChart';

type Catalog = {
  memory:WebAssembly.Memory;
  catalog_init(https:boolean,chart:boolean,trade:boolean):boolean;
  catalog_input(len:number):number;
  catalog_output():number;
  catalog_length():number;
  catalog_field(field:number):void;
  catalog_scope(index:number,enabled:boolean):void;
  catalog_scope_count():number;
  catalog_scope_text(index:number,label:boolean):void;
  catalog_selected():void;
  catalog_authorize(csrf:boolean):void;
  catalog_busy(value:boolean):void;
  catalog_disabled(control:number):boolean;
  catalog_token_state(revoked:boolean):number;
  catalog_reset_routes():void;
  catalog_add_category():number;
  catalog_index_route(category:number):void;
  catalog_filter():number;
  catalog_visible():number;
  catalog_text(key:number):void;
};

type Route={path:string;method:string;summary:string;category:string;source:string;auth:string;description?:string;operation:unknown};
type Inventory={items:Route[];errors:string[];schemas:Record<string,{components?:unknown}>;websockets:{path:string;auth:string}[]};
type Token={id:string;name:string;created:number;scopes:string[];revoked:boolean};

export function mountApiManagement(root:HTMLElement,mode:'settings'|'directory'){
  const wasm=browserInstance() as unknown as Catalog;
  const decoder=new TextDecoder();
  const output=()=>decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.catalog_output(),wasm.catalog_length()));
  function input(value:string){
    const ptr=wasm.catalog_input(value.length),units=new Uint16Array(wasm.memory.buffer,ptr,value.length);
    for(let i=0;i<value.length;i++)units[i]=value.charCodeAt(i);
  }
  function field(key:number,value:string){input(value);wasm.catalog_field(key)}
  function text(key:number){wasm.catalog_text(key);return output()}
  const secure=wasm.catalog_init(location.protocol==='https:',secureSettings,location.pathname.startsWith('/trade'));
  root.innerHTML=output().trim();
  const el=<T extends HTMLElement=HTMLElement>(selector:string)=>root.querySelector<T>(selector)!;
  const directory=mode==='directory';
  el('h2').remove();
  el('p').remove();
  if(!secure){
    const link=el<HTMLAnchorElement>('a');
    if(missingGateway){link.parentElement!.replaceChildren(gatewayNotice);return ()=>root.replaceChildren()}
    link.href=new URL(directory?'/chart?view=api':'/chart?settings=api',tradingOrigin).href;
    link.textContent=directory?'登录后查看全部接口':'登录后管理 API';
    link.parentElement!.replaceChildren(directory?'接口目录仅向已登录用户开放。':'管理地址与凭证需要登录安全看盘页。',link);
    return ()=>root.replaceChildren();
  }
  const notice=root.lastElementChild!, routes=el('.api-routes'), filters=el('.api-filters');
  const category=el<HTMLSelectElement>('.api-filters select'), search=el<HTMLInputElement>('.api-filters input');
  const table=el('tbody'), form=el<HTMLFieldSetElement>('fieldset'),name=el<HTMLInputElement>('fieldset input');
  const secretBox=el('.api-secret'),password=el<HTMLInputElement>('.api-secret input');
  const create=el<HTMLButtonElement>('[data-action=create]'), refresh=el<HTMLButtonElement>('[data-action=refresh]');
  const download=el<HTMLButtonElement>('[data-action=download]'), tableBox=el('.api-table');
  const drawing=el('.drawing-api-access');
  const disposeDrawing=directory?()=>{}:mountDrawingAccess(drawing);
  const template=el<HTMLTemplateElement>('template[data-streams]');
  const streamHeader=template.content.querySelector('h3')!,components=template.content.querySelector('details')!;
  let streams:HTMLElement[]=[], alerts:HTMLElement[]=[], inventory:Inventory|undefined,csrf='',active=true;
  let tokens:Token[]=[],visible=new Map<string,HTMLDetailsElement>();
  el('[data-base]').textContent=location.origin+'/api/v1';
  // Keep each view independent, including network reads. Never load credentials in the directory.
  const heading=filters.previousElementSibling!.previousElementSibling!;
  const intro=heading.nextElementSibling!;
  heading.remove();
  if(directory){
    while(root.firstElementChild&&root.firstElementChild!==intro)root.firstElementChild.remove();
  }else{
    intro.remove();filters.remove();routes.remove();template.remove();
  }
  secretBox.remove();
  function controls(){
    form.disabled=wasm.catalog_disabled(0);
    create.disabled=wasm.catalog_disabled(1);
    refresh.disabled=wasm.catalog_disabled(2);
    const confirm=table.querySelector<HTMLButtonElement>('[data-action=confirm]');
    if(confirm)confirm.disabled=refresh.disabled;
  }
  wasm.catalog_selected();
  const selected=output().split(',');
  if(!directory)for(let i=0;i<wasm.catalog_scope_count();i++){
    const label=document.createElement('label'),check=document.createElement('input');
    wasm.catalog_scope_text(i,false);
    check.type='checkbox';check.checked=selected.includes(output());
    check.onchange=()=>{wasm.catalog_scope(i,check.checked);controls()};
    wasm.catalog_scope_text(i,true);label.append(check,output());el('.api-permissions').append(label);
  }
  name.oninput=()=>{field(0,name.value);controls()};
  function showTokens(){
    table.replaceChildren();
    for(const t of tokens){
      const row=document.createElement('tr');
      row.dataset.id=t.id;
      const title=row.insertCell(),id=document.createElement('small');
      id.textContent=t.id;title.append(t.name,id);
      row.insertCell().textContent=t.scopes.join('、');
      row.insertCell().textContent=new Date(t.created*1000).toLocaleString();
      const cell=row.insertCell();input(t.id);
      const state=wasm.catalog_token_state(!!t.revoked);
      if(state===2)cell.textContent=text(9);
      else cell.innerHTML=text(state===1?11:10);
      table.append(row);
    }
    controls();
  }
  function showRoutes(refreshContent=false){
    const next=new Map<string,HTMLDetailsElement>();
    let cursor=routes.firstChild;
    const count=wasm.catalog_filter(),ptr=wasm.catalog_visible();
    const indices=new Uint32Array(wasm.memory.buffer,ptr,count).slice();
    for(const index of indices){
      const r=inventory!.items[index];
      const key=r.source+r.method+r.path;
      const d=visible.get(key)||document.createElement('details');
      if(refreshContent||!d.firstChild){
        if(!d.firstChild)d.innerHTML='<summary><b></b> <code></code><span></span><small></small></summary><p></p><pre></pre>';
        const summary=d.firstElementChild!;
        const values=[r.method,r.path,r.summary,text(r.source==='https'?6:7)+' · '+r.auth];
        for(let i=0;i<values.length;i++)summary.children[i].textContent=values[i];
        d.children[1].textContent=r.description||text(5);d.children[2].textContent=JSON.stringify(r.operation,null,2);
      }
      if(d!==cursor)routes.insertBefore(d,cursor);
      cursor=d.nextSibling;next.set(key,d);
    }
    for(const [key,node] of visible)if(!next.has(key))node.remove();
    visible=next;
    filters.querySelector('span')!.textContent=String(next.size)+text(8);
  }
  function showInventory(data:Inventory){
    const filter=category.value;
    inventory=data;download.disabled=false;
    while(category.options.length>1)category.remove(1);
    wasm.catalog_reset_routes();
    for(const r of data.items){
      input(r.category);const group=wasm.catalog_add_category();
      if(group===category.options.length-1)category.add(new Option(r.category,r.category));
      input([r.path,r.method,r.summary,r.auth].join(' '));wasm.catalog_index_route(group);
    }
    category.value=filter;
    for(const node of alerts)node.remove();
    alerts=data.errors.map(s=>{const p=document.createElement('p');p.setAttribute('role','alert');p.textContent=s;routes.before(p);return p});
    showRoutes(true);
    template.before(streamHeader);
    for(const node of streams)node.remove();
    streams=data.websockets.map(w=>{
      const p=document.createElement('p'),code=document.createElement('code');code.textContent='WebSocket '+w.path;
      p.append(code,' · '+w.auth);template.before(p);return p;
    });
    components.querySelector('pre')!.textContent=JSON.stringify(Object.fromEntries(Object.entries(data.schemas).map(([k,s])=>[k,s.components])),null,2);
    template.before(components);
  }
  search.oninput=()=>{field(1,search.value);showRoutes()};
  category.onchange=()=>{field(2,category.value);showRoutes()};
  async function request(path:string,method='GET',body?:unknown,header=csrf){
    const response=await fetch('/api/trade/api-management/'+path,{method,headers:{'Content-Type':'application/json','X-CSRF-Token':header},body:body===undefined?undefined:JSON.stringify(body)});
    const data=await response.json();
    if(!response.ok)throw Error(typeof data.detail==='string'?data.detail:text(0));
    return data;
  }
  async function reloadTokens(header=csrf){
    const data=await request('tokens','GET',undefined,header);if(active){tokens=data.items;showTokens()}
  }
  async function reloadInventory(header=csrf){
    const data=await request('inventory','GET',undefined,header);if(active)showInventory(data);
  }
  async function action(operation:()=>Promise<void>){
    wasm.catalog_busy(true);notice.textContent='';controls();
    try{await operation()}catch(e){if(active)notice.textContent=String(e instanceof Error?e.message:e)}
    finally{if(active){wasm.catalog_busy(false);controls()}}
  }
  root.onclick=e=>{
    const button=(e.target as HTMLElement).closest<HTMLButtonElement>('button[data-action]');
    if(!button||button.disabled)return;
    if(directory!==['refresh','download'].includes(button.dataset.action||''))return;
    const id=button.closest('tr')?.dataset.id||'';
    switch(button.dataset.action){
      case 'create':void action(async()=>{
        wasm.catalog_selected();
        const result=await request('tokens','POST',{name:name.value,scopes:output().split(',')});
        if(!active)return;
        password.value=result.token||'';
        if(password.value)tableBox.before(secretBox);else secretBox.remove();
        notice.textContent=text(2);await reloadTokens();
      });break;
      case 'copy':void action(async()=>{await navigator.clipboard.writeText(password.value);if(active)notice.textContent=text(3)});break;
      case 'clear':password.value='';secretBox.remove();break;
      case 'cancel':case 'revoke':field(3,button.dataset.action==='cancel'?'':id);showTokens();break;
      case 'confirm':void action(async()=>{await request('tokens/'+id,'DELETE');if(!active)return;field(3,'');showTokens();await reloadTokens();if(active)notice.textContent=text(4)});break;
      case 'refresh':void action(()=>reloadInventory());break;
      case 'download':{
        const url=URL.createObjectURL(new Blob([JSON.stringify(inventory!.schemas,null,2)],{type:'application/json'}));
        const a=document.createElement('a');a.href=url;a.download='nas-market-openapi.json';a.click();URL.revokeObjectURL(url);break;
      }
    }
  };
  void action(async()=>{
    const auth=await (await fetch('/api/trade/auth')).json();
    if(!active)return;
    if(!auth.authenticated)throw Error(text(1));
    csrf=auth.csrf;wasm.catalog_authorize(!!csrf);controls();
    if(directory)await reloadInventory('');else await reloadTokens('');
  });
  return ()=>{active=false;root.onclick=null;password.value='';disposeDrawing();root.replaceChildren()};
}
