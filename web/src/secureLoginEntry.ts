import {mountLoginCard,takeSetupCode,type LoginAuth,type LoginFields} from './operatorLogin';
import {secureChart,setChartCsrf} from './secureChart';
import {createThemeModel} from './themeModel';
import {applyTheme,initialTheme,observeTheme,sharedTheme} from './themeSync';
import icons from './loginThemeIcons.html?raw';
import './style.css';
import './theme.css';
import './trading.css';
import './workflow.css';
import './controls.css';
import './marketAccess.css';

function mountLoginTheme(host:HTMLElement){
  const model=createThemeModel(initialTheme);
  const button=document.createElement('button'),alert=document.createElement('span');
  alert.className='theme-sync-error';alert.setAttribute('role','alert');
  button.className='theme-toggle';button.type='button';
  const template=document.createElement('template');template.innerHTML=icons;
  const [moon,sun]=Array.from(template.content.children);
  host.prepend(button);
  let active=true;
  function render(){
    if(!active)return;
    const {theme,ready,saving,error}=model.state();
    applyTheme(theme);
    const label=theme==='light'?'切换到夜间主题':'切换到白天主题';
    button.setAttribute('aria-label',label);button.title=saving?'正在保存主题':label;
    button.disabled=!ready||saving;button.setAttribute('aria-busy',String(saving));
    button.replaceChildren(theme==='light'?moon:sun);
    if(error){alert.textContent=error;button.after(alert)}else alert.remove();
  }
  render();
  const stop=observeTheme(model,render);
  button.onclick=async()=>{
    const next=model.write();if(!next)return;
    render();
    try{model.finishWrite((await sharedTheme({value:next})).value)}catch{model.finishWrite('error')}
    render();
  };
  return ()=>{active=false;stop();button.onclick=null};
}

export async function mountSecureLogin(root:HTMLElement,enter:(auth:LoginAuth)=>Promise<void>){
  let csrf='',auth:LoginAuth|null=null,busy=false,problem='';
  const page=document.createElement('div'),card=document.createElement('div');
  page.className='trade-terminal trade-login';card.className='trade-login-card';
  const endTheme=mountLoginTheme(card);
  let form:ReturnType<typeof mountLoginCard>|undefined;
  const update=()=>form?.update(auth,busy,problem);
  async function enterSession(result:LoginAuth){
    csrf=result.csrf||'';
    if(secureChart)setChartCsrf(csrf);
    await enter(result);
    endTheme();form?.dispose();form=undefined;
  }
  async function api(path:string,body?:LoginFields){
    const response=await fetch('/api/trade/'+path,{method:body?'POST':'GET',credentials:'same-origin',
      headers:body?{'Content-Type':'application/json','X-CSRF-Token':csrf}:{},body:body?JSON.stringify(body):undefined});
    const result=await response.json();
    if(!response.ok){
      if(response.status===401)auth={authenticated:false};
      throw Error(result.detail||'请求失败');
    }
    return result;
  }
  async function submit(endpoint:string,fields:LoginFields){
    if(busy)return;
    busy=true;problem='';update();
    try{
      const result=await api(endpoint,fields);
      form?.clear();
      if(result.authenticated)await enterSession(result);
      else{csrf=result.csrf||'';auth=result;}
    }catch(e){problem=e instanceof Error?e.message:String(e)}
    finally{busy=false;update()}
  }
  if(secureChart){
    const waiting=document.createElement('div');waiting.className='trade-login';
    waiting.textContent='正在检查交易平台登录状态…';root.replaceChildren(waiting);
    let checked:LoginAuth|undefined;
    try{checked=await fetch('/api/trade/auth').then(r=>r.json())}catch{/* Retry on the login card. */}
    if(checked?.authenticated){await enterSession(checked);return}
    setChartCsrf(checked?.csrf||'');
  }
  page.append(card);root.replaceChildren(page);
  form=mountLoginCard(card,takeSetupCode(),(path,fields)=>void submit(path,fields));
  try{
    const result=await api('auth');
    csrf=result.csrf||'';
    if(result.authenticated){await enterSession(result);return}
    auth=result;
  }catch(e){problem=e instanceof Error?e.message:String(e)}
  update();
}
