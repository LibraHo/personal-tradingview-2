import {browserInstance} from './browserModel';

type Engine={
  memory:WebAssembly.Memory;
  login_status(ready:boolean,setup:boolean,busy:boolean):void;
  login_disabled():boolean;
  login_text(i:number):number;
  login_length(i:number):number;
};
export type LoginAuth={authenticated?:boolean;setup_required?:boolean;csrf?:string};
export type LoginFields={password:string;setup_code?:string};
export type SubmitLogin=(endpoint:string,fields:LoginFields)=>void;

export function takeSetupCode() {
  const value=new URLSearchParams(location.hash.slice(1)).get('setup')||'';
  if(location.hash)history.replaceState(null,'',location.pathname+location.search);
  return value;
}

export function mountLoginCard(card:HTMLElement,setupCode:string,submit:SubmitLogin){
  const engine=browserInstance() as unknown as Engine;
  const decoder=new TextDecoder();
  const text=(i:number)=>decoder.decode(new Uint8Array(engine.memory.buffer,engine.login_text(i),engine.login_length(i)));
  // The layout is a literal compiled into the module. Server messages use textContent.
  card.insertAdjacentHTML('beforeend',text(0));
  const heading=card.querySelector('h1')!;
  const setup=card.querySelector<HTMLLabelElement>('[data-setup]')!;
  const token=setup.querySelector('input')!,form=card.querySelector('form')!;
  const caption=form.querySelector('span')!,password=form.querySelector('input')!,button=form.querySelector('button')!;
  const error=card.querySelector<HTMLElement>('.trade-error')!,notice=card.querySelector<HTMLElement>('.trade-notice')!;
  const footer=card.querySelector('small')!;
  token.value=setupCode;

  function message(node:HTMLElement,value:string,anchor:Node){
    if(value){
      node.textContent=value;
      if(!node.parentNode)card.insertBefore(node,anchor);
    }else node.remove();
  }
  function update(auth:LoginAuth|null,busy:boolean,problem='',info=''){
    engine.login_status(!!auth,!!auth?.setup_required,busy);
    if(auth?.setup_required){if(!setup.parentNode)form.before(setup)}else setup.remove();
    heading.textContent=text(1);caption.textContent=text(2);
    button.textContent=text(3);password.setAttribute('autocomplete',text(4));
    button.disabled=!!engine.login_disabled();
    message(notice,info,footer);
    message(error,problem,notice.parentNode?notice:footer);
  }
  form.onsubmit=e=>{
    e.preventDefault();
    if(!engine.login_disabled())submit(text(5),{password:password.value,setup_code:token.value||undefined});
  };
  update(null,false);
  return {update,setSetupCode(value:string){token.value=value},clear(){password.value='';token.value=''},dispose(){
    form.onsubmit=null;password.value='';token.value='';
    for(const child of Array.from(card.children))if(!child.hasAttribute('data-login-theme'))child.remove();
  }};
}
