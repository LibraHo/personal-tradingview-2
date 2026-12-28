import {securitySearch} from './securitySearchModel';

type Result={symbol:string;name:string;kind?:'stock'|'index'|'etf'|'us_equity'|'industry'|'concept'|'other'};
export type SearchProps={
 market:'US'|'CN';knownNames:Record<string,string>;query:string;onQuery:(value:string)=>void;
 onView:(symbol?:string,name?:string)=>void;onAdd:(symbol?:string,name?:string)=>void;
};

// One inflight catalog request per market/category, independent of keystrokes.
const directories=new Map<string,{expires:number;rows:Promise<Result[]>}>();
function boardDirectory(market:string,kind:'industry'|'concept'|'other'){
 const url='/api/radar/catalog?market='+market+'&kind='+kind;
 const hit=directories.get(url);
 if(hit&&hit.expires>Date.now())return hit.rows;
 const rows=fetch(url,{signal:AbortSignal.timeout(10000)}).then(async response=>{
  if(!response.ok)throw Error();
  const data=await response.json();
  return data.rows.filter((r:Result)=>typeof r.symbol==='string'&&typeof r.name==='string')
    .map(({symbol,name}:Result)=>({symbol,name,kind})) as Result[];
 }).catch(()=>[] as Result[]);
 directories.set(url,{expires:Date.now()+600000,rows});
 void rows.then(items=>{const entry=directories.get(url);if(!items.length&&entry?.rows===rows)entry.expires=Date.now()+30000});
 return rows;
}
export function mountSecuritySearch(root:HTMLDivElement,id:string,initial:SearchProps){
 const model=securitySearch<Result>();
 let props=initial,query=initial.query,results:Result[]=[],message='',disposed=false;
 let controller:AbortController|undefined,timer:ReturnType<typeof setTimeout>|undefined;
 const add=document.createElement('div'),input=document.createElement('input');
 const view=document.createElement('button'),join=document.createElement('button');
 add.className='add-symbol';
 input.setAttribute('role','combobox');input.setAttribute('aria-label','证券名称或代码');
 input.setAttribute('aria-keyshortcuts','/');input.title='按 / 搜索证券';
 input.setAttribute('aria-autocomplete','list');input.setAttribute('aria-controls',id);input.maxLength=32;
 view.title='只查看行情，不加入自选';view.textContent='查看';
 join.title='加入当前分组';join.setAttribute('aria-label',join.title);join.textContent='＋';
 add.append(input,view,join);root.replaceChildren(add);
 const list=document.createElement('div');list.id=id;list.className='stock-search-results';
 list.setAttribute('role','listbox');list.setAttribute('aria-label','证券搜索结果');
 const status=document.createElement('p');status.setAttribute('role','status');
 let displayed:Result[]|undefined,options:HTMLButtonElement[]=[];
 let previousSelected=-1;
 const example=()=>props.market==='CN'?'SH.000001':'US.AAPL';

 function render(){
  if(disposed)return;
  const {open,selected,loading}=model.state(),expanded=open&&!!query.trim();
  input.placeholder=props.market==='CN'?'股票、指数、ETF 或板块':'美股、板块名称或代码';
  if(input.value!==query)input.value=query;
  input.setAttribute('aria-expanded',String(expanded));
  if(expanded&&results[selected])input.setAttribute('aria-activedescendant',id+'-'+selected);
  else input.removeAttribute('aria-activedescendant');
  if(!expanded){list.remove();previousSelected=-1;return}
  if(!list.isConnected)root.append(list);
  const changed=displayed!==results;
  if(changed){
   // Reuse focused options across refreshes whose order or labels changed.
   const existing=new Map(options.map(button=>[button.dataset.symbol,button]));
   options=results.map((row,i)=>{
    let button=existing.get(row.symbol);
    if(button)existing.delete(row.symbol);
    else{
     button=document.createElement('button');button.setAttribute('role','option');
     button.append(document.createElement('strong'),document.createElement('span'));
     button.onmousedown=e=>e.preventDefault();
    }
    button.id=id+'-'+i;button.dataset.symbol=row.symbol;
    button.children[0].textContent=row.name;
    button.children[1].textContent=row.symbol+' · '+(row.kind==='industry'?'行业板块':row.kind==='concept'?'概念板块':row.kind==='other'?'板块':row.kind==='etf'?'ETF':row.kind==='index'?'指数':row.kind?'股票':'本地记录');
    button.onmouseenter=()=>{model.hover(i);render()};
    button.onclick=()=>{props.onView(row.symbol,row.name);setOpen(false)};
    return button;
   });
   for(const button of existing.values())button.remove();
   options.forEach((button,i)=>{if(list.children[i]!==button)list.insertBefore(button,list.children[i]??null)});
   displayed=results;
  }
  if(changed||selected!==previousSelected){
   options.forEach((button,i)=>{button.className=selected===i?'highlighted':'';button.setAttribute('aria-selected',String(i===selected))});
   options[selected]?.scrollIntoView({block:'nearest',inline:'nearest'});
   previousSelected=selected;
  }
  const text=loading?(results.length?'':'正在搜索…'):(message||(!results.length?'未找到匹配证券，可输入完整代码，如 '+example()+'。':''));
  if(text){status.textContent=text;if(status.parentNode!==list)list.append(status)}else status.remove();
 }

 function cancel(){controller?.abort();controller=undefined;clearTimeout(timer)}
 function refresh(){
  cancel();
  const {open,composing}=model.state(),keyword=model.keyword(query);
  const key=props.market+'/'+keyword,enabled=open&&!composing&&!!keyword;
  const hit=enabled?model.lookup(key,Date.now()):undefined;
  const ticket=model.begin(!!keyword,!!hit);
  if(!enabled){render();return}
  message='';
  if(hit){results=hit;render()}
  if(!hit){results=model.local(props.market,props.knownNames);render()}
  const request=new AbortController();controller=request;
  const params=new URLSearchParams({market:props.market,q:keyword});
  let boards:Result[]=[],securities:Result[]=[];
  function display(){
   if(request.signal.aborted)return;
   const combined=model.withBoards(keyword,securities,boards);
   if(!model.receive(ticket,combined.length,true))return;
   results=combined;render();
  }
  function loadDirectories(){
   for(const kind of ['industry','concept','other'] as const){
    void boardDirectory(props.market,kind).then(items=>{
     if(request.signal.aborted||!items.length)return;
     boards.push(...items);
     if(securities.length||!model.state().loading)display();
    });
   }
  }
  async function search(){
   try{
    const response=await fetch('/api/symbols/search?'+params,{signal:request.signal});
    if(!response.ok)throw Error();
    const data=await response.json(),rows:Result[]=Array.isArray(data.results)?data.results:[];
    if(request.signal.aborted||!model.receive(ticket,rows.length,true))return;
    const delay=model.received(key,rows,Date.now(),!!data.stale,!!data.refreshing);
    securities=rows;message=data.message||'';display();
    if(delay)timer=setTimeout(search,delay);
   }catch{
    if(request.signal.aborted||!model.receive(ticket,0,false))return;
    message='证券搜索暂不可用，可直接输入完整代码。';if(boards.length)display();
   }
   render();
  }
  timer=setTimeout(()=>{if(hit)securities=hit;loadDirectories();if(!hit)void search()},100);
 }
 function setOpen(open:boolean){
  if(disposed)return;
  if(model.state().open===open){render();return}
  model.open(open);refresh();
 }
 function submit(add=false){
  const {selected,loading,navigated}=model.state();
  const row=!loading||navigated?results[selected]:undefined;
  const choice=model.submit(query,props.market,row,navigated);
  const action=add?props.onAdd:props.onView;
  if(!choice)return;
  if(choice===1&&row)action(row.symbol,row.name);
  else if(choice===2)action();
  else{
   setOpen(true);
   message=loading?'正在搜索…':'请从结果中选择，或输入完整代码，如 '+example()+'。';render();return;
  }
  setOpen(false);
 }
 input.oninput=()=>{
  query=input.value;results=[];message='';model.input(!!query.trim());props.onQuery(query);refresh();
 };
 input.onfocus=()=>setOpen(true);
 input.addEventListener('compositionstart',()=>{model.compose(true);refresh()});
 input.addEventListener('compositionend',()=>{model.compose(false);refresh()});
 input.onkeydown=e=>{
  if(e.isComposing||model.state().composing)return;
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
   e.preventDefault();const wasOpen=model.state().open;model.move(e.key==='ArrowDown',results.length);
   if(wasOpen)render();else refresh();
  }else if(e.key==='Escape')setOpen(false);
  else if(e.key==='Enter'){e.preventDefault();submit()}
 };
 view.onclick=()=>submit();join.onclick=()=>submit(true);
 const blur=(e:FocusEvent)=>{if(!root.contains(e.relatedTarget as Node|null))setOpen(false)};
 root.addEventListener('focusout',blur);
 render();
 return {
  update(next:SearchProps){
   const changed=next.query!==query||next.market!==props.market||next.knownNames!==props.knownNames;
   props=next;query=next.query;if(changed)refresh();else render();
  },
  dispose(){disposed=true;cancel();root.removeEventListener('focusout',blur);root.replaceChildren()}
 };
}
