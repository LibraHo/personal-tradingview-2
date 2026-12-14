import {createRoot} from 'react-dom/client';
import {flushSync} from 'react-dom';
import Original from 'frozen-mark-panel';
import Current from '../src/MainMarkSettings';
import type {Indicator} from '../src/indicators';

const host=document.querySelector<HTMLElement>('#host')!;
const initial=()=>({name:'KDJ',params:'{"x":7,"limitDead":false,"deadAbove":88}',colors:{unrelated:'#445566'}} as Indicator);
const frame=()=>new Promise<void>(resolve=>requestAnimationFrame(()=>resolve()));
async function replay(Component:typeof Current){
  let indicator=initial();
  const log:unknown[]=[],states:string[]=[],root=createRoot(host);
  const render=()=>root.render(<Component indicator={indicator} onChange={patch=>{
    log.push(patch);indicator={...indicator,...patch};render();
  }}/>);
  const show=(patch:Partial<Indicator>)=>flushSync(()=>{indicator={...indicator,...patch};render()});
  function state(label:string){
    const controls=Array.from(host.querySelectorAll<HTMLInputElement>('input,select,button,summary')).map(node=>[
      node.tagName,node.type,node.getAttribute('aria-label'),node.value,node.checked,node.disabled,
      node===document.activeElement,
    ]);
    const details=host.querySelector('details');
    states.push(JSON.stringify({label,text:host.textContent,open:details?.open,controls,indicator,log:log.splice(0)}));
  }
  const input=(selector:string)=>host.querySelector<HTMLInputElement>(selector)!;
  async function action(label:string,fn:()=>void){fn();await frame();state(label)}
  const value=(el:HTMLInputElement,next:string)=>{
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el),'value')!.set!.call(el,next);
  };
  try{
    show({});state('initial');
    await action('open',()=>host.querySelector('summary')!.click());
    for(const name of ['KDJ','MACD','MSIGM8','SIXPULSE','SIXPULSE_SIGNAL','KDJ_CANDLE'] as const){
      show({name});state(name);
      const mode=input('select');
      await action(name+' mode',()=>{mode.focus();value(mode,'candle');mode.dispatchEvent(new Event('change',{bubbles:true}))});
      const color=input('input[type=color]');
      await action(name+' repaint',()=>{color.focus();value(color,'#003377');color.dispatchEvent(new Event('input',{bubbles:true}));color.dispatchEvent(new Event('change',{bubbles:true}))});
      if(name.startsWith('KDJ')){
        const number=()=>input('input[type=number]');
        await action('editing',()=>{number().focus();value(number(),'39.5')});
        await action('accept threshold',()=>number().blur());
        await action('invalid threshold',()=>{number().focus();value(number(),'101');number().blur()});
        await action('empty threshold',()=>{number().focus();value(number(),'');number().blur()});
        await action('disable filter',()=>input('input[type=checkbox]').click());
      }
      await action('defaults',()=>host.querySelector<HTMLButtonElement>('button')!.click());
    }
    for(const params of ['bad','[]','null','{"deadAbove":0}','{}']){
      show({params});state('JSON '+params);
    }
    show({name:'SAR'});state('no marks');
    return states;
  }finally{flushSync(()=>root.unmount())}
}
try{
 const old=await replay(Original),current=await replay(Current);
 // V2 intentionally keeps raw pane signals off the price chart by default.
 // Derive the expected controls from the frozen V1 UI, keeping explicit choices
 // and every other field (including emitted changes) subject to exact parity.
 const defaults:Record<string,string[]>={
   KDJ:['低位金叉','高位死叉'],MACD:['golden','dead'],
   SIXPULSE_SIGNAL:['sixRed','sixGreen','downThree','upThree'],
 };
 if(old.length!==current.length)throw Error('state count mismatch');
 for(let i=0;i<old.length;i++){
   const expected=JSON.parse(old[i]);
   const {name,params}=expected.indicator;
   const keys=defaults[name];
   if(keys&&expected.controls.length){
     const overrides=JSON.parse(params)?.mainMarkModes??{};
     const modes=expected.controls.filter((control:unknown[])=>control[0]==='SELECT');
     keys.forEach((key,index)=>{
       if(Object.hasOwn(overrides,key))return;
       if(modes[index]?.[3]!=='arrow')throw Error('unexpected V1 default '+key);
       modes[index][3]='off';
     });
   }
   if(JSON.stringify(expected)!==current[i])throw Error('state '+i+' '+JSON.stringify(expected)+' / '+current[i]);
 }
 document.body.dataset.result=String(current.length);
}catch(error){document.body.dataset.error=String(error)}
