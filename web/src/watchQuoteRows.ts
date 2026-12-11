import {browserInstance} from './browserModel';
import markup from './watchQuoteRow.html?raw';

export type StockQuote={symbol:string;name:string;price:number|null;change_percent:number|null;
  pre_price:number|null;pre_change_percent:number|null;after_price:number|null;after_change_percent:number|null;
  overnight_price:number|null;overnight_change_percent:number|null;update_time:string};
export type QuoteListProps={symbols:string[];market:'US'|'CN';names:Record<string,string>;quotes:Record<string,StockQuote>;
  current:string;featured:string[];onSelect:(symbol:string)=>void;onFavorite:(symbol:string)=>void;onRemove:(symbol:string)=>void};

type Engine={
  memory:WebAssembly.Memory;
  quote_row_input(length:number):number;
  quote_row_project(symbolLength:number,nameLength:number,us:boolean,favorite:boolean,present:number,price:number,change:number,
    afterPrice:number,afterChange:number,nightPrice:number,nightChange:number):number;
  quote_row_field(index:number):number;
  quote_row_length(index:number):number;
  quote_row_tone(value:number,present:boolean):number;
};

function rowNodes(template:HTMLTemplateElement) {
  const root=template.content.firstElementChild!.cloneNode(true) as HTMLDivElement;
  const select=root.querySelector<HTMLButtonElement>('.watch-open')!;
  const favorite=root.querySelector<HTMLButtonElement>('.watch-star')!;
  const remove=root.querySelector<HTMLButtonElement>('.watch-remove')!;
  const caption=root.querySelector<HTMLElement>('small')!;
  const name=root.querySelector<HTMLElement>('strong')!;
  const details=root.querySelector<HTMLElement>('.watch-details')!;
  const hours=root.querySelector<HTMLElement>('.watch-hours')!;
  const [after,night]=Array.from(hours.children) as HTMLElement[];
  return {root,select,favorite,remove,caption,name,details,hours,after,night,
    price:root.querySelector<HTMLElement>('.watch-price')!,change:root.querySelector<HTMLElement>('.watch-change')!,
    star:favorite.querySelector('svg')!,afterChange:after.querySelector('b')!,nightChange:night.querySelector('b')!};
}
type Row=ReturnType<typeof rowNodes>;
type Presentation={quote?:StockQuote;name:string;us:boolean;active:boolean;favorite:boolean};

export function mountWatchQuotes(root:HTMLElement) {
  const engine=browserInstance() as unknown as Engine;
  const template=document.createElement('template');
  template.innerHTML=markup;
  const presentations=new WeakMap<Row,Presentation>();
  let rows=new Map<string,Row[]>(),props:QuoteListProps;
  function field(index:number){
    const length=engine.quote_row_length(index);
    const text=new Uint16Array(engine.memory.buffer,engine.quote_row_field(index),length);
    let value='';
    for(let i=0;i<length;i+=8192)value+=String.fromCharCode(...text.subarray(i,i+8192));
    return value;
  }
  function tone(value:number|null|undefined){
    return ['flat','gain','loss'][engine.quote_row_tone(value??0,value!=null)];
  }
  function render(row:Row,symbol:string,p:Presentation){
    const prev=presentations.get(row);
    if(prev&&prev.us===p.us&&prev.name===p.name&&prev.active===p.active&&prev.favorite===p.favorite&&prev.quote===p.quote)return;
    const q=p.quote,updated=q?.update_time||'',text=symbol+p.name+updated;
    const ptr=engine.quote_row_input(text.length);
    const units=new Uint16Array(engine.memory.buffer,ptr,text.length);
    for(let i=0;i<text.length;i++)units[i]=text.charCodeAt(i);
    const present=Number(q?.price!=null)|Number(q?.change_percent!=null)<<1|
      Number(q?.after_change_percent!=null)<<2|Number(q?.overnight_change_percent!=null)<<3;
    const sessions=engine.quote_row_project(symbol.length,p.name.length,p.us,p.favorite,present,q?.price??0,q?.change_percent??0,
      q?.after_price??0,q?.after_change_percent??0,q?.overnight_price??0,q?.overnight_change_percent??0);
    row.root.dataset.active=String(p.active);
    if(p.active)row.select.setAttribute('aria-current','true');else row.select.removeAttribute('aria-current');
    row.name.textContent=row.name.title=field(0);row.caption.textContent=row.caption.title=field(1);
    row.price.textContent=field(2);row.change.textContent=field(3);row.change.dataset.tone=tone(q?.change_percent);
    row.select.setAttribute('aria-label',field(4));row.select.title=field(5);
    row.favorite.title=field(6);row.favorite.setAttribute('aria-label',field(7));row.favorite.setAttribute('aria-pressed',String(p.favorite));
    row.star.setAttribute('fill',p.favorite?'currentColor':'none');
    row.remove.setAttribute('aria-label',field(8));
    if(p.active){if(!row.remove.parentNode)row.caption.after(row.remove)}else row.remove.remove();
    row.afterChange.textContent=field(9);row.afterChange.dataset.tone=tone(q?.after_change_percent);
    row.nightChange.textContent=field(10);row.nightChange.dataset.tone=tone(q?.overnight_change_percent);
    if(sessions&1){if(!row.after.parentNode)row.hours.prepend(row.after)}else row.after.remove();
    if(sessions&2){if(!row.night.parentNode)row.hours.append(row.night)}else row.night.remove();
    if(sessions){if(!row.hours.parentNode)row.details.append(row.hours)}else row.hours.remove();
    presentations.set(row,p);
  }
  return {
    update(next:QuoteListProps){
      props=next;
      const nextRows=new Map<string,Row[]>(),featured=new Set(props.featured);
      let cursor=root.firstChild;
      for(const symbol of props.symbols){
        const siblings=nextRows.get(symbol)??[],previous=rows.get(symbol);
        let row=previous?.[siblings.length];
        if(!row){
          row=rowNodes(template);
          row.select.onclick=()=>props.onSelect(symbol);
          row.favorite.onclick=()=>props.onFavorite(symbol);
          row.remove.onclick=()=>props.onRemove(symbol);
        }
        const quote=props.quotes[symbol];
        render(row,symbol,{us:props.market==='US',quote,name:props.names[symbol]||quote?.name||'',
          active:props.current===symbol,favorite:featured.has(symbol)});
        siblings.push(row);nextRows.set(symbol,siblings);
        if(row.root!==cursor)root.insertBefore(row.root,cursor);
        cursor=row.root.nextSibling;
      }
      for(const [symbol,old] of rows)for(let i=nextRows.get(symbol)?.length??0;i<old.length;i++)old[i].root.remove();
      rows=nextRows;
    },
    dispose(){rows.clear();root.replaceChildren()},
  };
}
