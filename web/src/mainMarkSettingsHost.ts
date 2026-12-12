import type {Indicator} from './indicators';
import {markPanel,type MarkMode} from './mainMarkModel';
import {markPlan,kdjThreshold} from './mainMarks';

type Props={indicator:Indicator;onChange:(patch:Partial<Indicator>)=>void};
type Params=Record<string,any>;
export function mainMarkParams(indicator:Indicator):Params|null{
  if(!markPanel(indicator.name).rows.length)return null;
  try{
    const p=JSON.parse(indicator.params);
    return p && typeof p==='object' && !Array.isArray(p)?p:null;
  }catch{return null}
}

export function mountMarkSettings(root:HTMLDetailsElement,initial:Props,parsed:Params){
  const element=<K extends keyof HTMLElementTagNameMap>(tag:K,text='')=>{
    const node=document.createElement(tag);
    if(text)node.textContent=text;
    return node;
  };
  const grid=element('div'),filters=element('div'),note=element('p'),footer=element('p','这些设置仅影响主图显示。');
  grid.className='main-mark-grid';
  filters.className='main-mark-filters';
  const reset=element('button','恢复默认主图标识');
  reset.type='button';
  root.replaceChildren(element('summary','主图标识'),
    element('p','每项可单独设置。多项同时染色时，本表靠前的信号优先。跨指标时，指标列表中靠后的优先。'),grid,footer,reset);
  let props=initial,params=parsed;
  const marks=new Map<string,ReturnType<typeof markRow>>();
  type Threshold='goldenBelow'|'deadAbove';
  const limits=new Map<string,{row:HTMLElement;toggle:HTMLInputElement;number:HTMLInputElement;identity:string}>();
  const patch=(changes:Params)=>props.onChange({params:JSON.stringify({...params,...changes})});

  function markRow(key:string,labelText:string){
    const row=element('div'),label=element('span',labelText),mode=element('select'),color=element('input');
    row.className='main-mark-row';
    mode.setAttribute('aria-label',labelText+'主图标识');
    for(const [value,title] of [['off','关闭'],['arrow','箭头'],['candle','K 线染色']])mode.add(new Option(title,value));
    mode.onchange=()=>patch({mainMarkModes:{...params.mainMarkModes,[key]:mode.value as MarkMode}});
    color.type='color';
    color.setAttribute('aria-label',labelText+'主图颜色');
    let observed=color.value;
    const change=()=>{
      if(color.value===observed)return;
      observed=color.value;
      props.onChange({colors:{...props.indicator.colors,[key]:color.value}});
    };
    color.oninput=change;color.onchange=change;
    row.append(label,mode,color);
    return {row,mode,syncColor(value:string){
      const css=String(value);
      if(color.value!==css.toLowerCase())color.value=css;
      observed=color.value;
    }};
  }
  function numberInput(key:Threshold,title:string){
    const number=element('input');
    number.type='number';number.min='0';number.max='100';number.step='any';
    number.setAttribute('aria-label',title+'阈值');
    number.defaultValue=String(kdjThreshold(params,key));
    number.onblur=()=>{
      if(number.value.trim() && number.validity.valid)patch({[key]:number.valueAsNumber});
      else number.value=String(kdjThreshold(params,key));
    };
    return number;
  }
  function update(next:Props,p:Params){
    props=next;params=p;
    const {indicator}=props,panel=markPanel(indicator.name);
    const keep=new Set(panel.rows.map(r=>r.key));
    for(const [key,el] of marks)if(!keep.has(key)){el.row.remove();marks.delete(key)}
    const {styles}=markPlan(indicator,p);
    panel.rows.forEach((def,i)=>{
      let entry=marks.get(def.key);
      if(!entry){entry=markRow(def.key,def.label);marks.set(def.key,entry)}
      const style=styles[def.key];
      if(entry.mode.value!==style.mode)entry.mode.value=style.mode;
      entry.syncColor(style.color);
      if(grid.children[i]!==entry.row)grid.insertBefore(entry.row,grid.children[i]??null);
    });
    if(panel.filters.length){
      if(filters.parentElement!==root)root.insertBefore(filters,footer);
      for(const [flag,key,title] of panel.filters){
        const identity=String(p[key]);
        let entry=limits.get(flag);
        if(!entry){
          const row=element('div'),label=element('label'),toggle=element('input'),number=numberInput(key,title);
          toggle.type='checkbox';toggle.onchange=()=>patch({[flag]:toggle.checked});
          label.append(toggle,title);row.append(label,number);filters.append(row);
          entry={row,toggle,number,identity};limits.set(flag,entry);
        }else if(entry.identity!==identity){
          const replacement=numberInput(key,title);
          entry.number.replaceWith(replacement);entry.number=replacement;entry.identity=identity;
        }
        entry.toggle.checked=p[flag]!==false;
        entry.number.disabled=p[flag]===false;
        entry.number.defaultValue=String(kdjThreshold(p,key));
      }
    }else{filters.remove();filters.replaceChildren();limits.clear()}
    if(panel.note){
      note.textContent=panel.note;
      if(note.parentElement!==root)root.insertBefore(note,footer);
    }else note.remove();
    // Keep filters ahead of the shared explanatory paragraph when switching indicator types.
    if(filters.parentElement===root && filters.nextSibling!==note)root.insertBefore(filters,note);
  }
  reset.onclick=()=>{
    const panel=markPanel(props.indicator.name),next={...params},colors={...props.indicator.colors};
    for(const key of panel.clear)delete next[key];
    for(const row of panel.rows)delete colors[row.key];
    props.onChange({params:JSON.stringify(next),colors});
  };
  update(initial,parsed);
  return {update,dispose(){root.replaceChildren();marks.clear();limits.clear()}};
}
