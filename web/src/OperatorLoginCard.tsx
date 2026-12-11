import {useLayoutEffect,useRef} from 'react';
import {ThemeToggle} from './Theme';
import {mountLoginCard,type LoginAuth,type SubmitLogin} from './operatorLogin';

export default function OperatorLoginCard({auth,busy,error,notice,embedded,setupCode,onSubmit}:{
  auth:LoginAuth|null;busy:boolean;error:string;notice:string;embedded:boolean;setupCode:string;onSubmit:SubmitLogin;
}){
  const card=useRef<HTMLDivElement>(null);
  const live=useRef<ReturnType<typeof mountLoginCard>|null>(null);
  const submit=useRef(onSubmit);submit.current=onSubmit;
  useLayoutEffect(()=>{
    const core=mountLoginCard(card.current!,setupCode,(path,fields)=>submit.current(path,fields));
    live.current=core;
    return ()=>{core.dispose();live.current=null};
  },[]);
  useLayoutEffect(()=>{live.current?.setSetupCode(setupCode)},[setupCode]);
  useLayoutEffect(()=>{live.current?.update(auth,busy,error,notice)},[setupCode,auth,busy,error,notice]);
  return <div className="trade-terminal trade-login"><div className="trade-login-card" ref={card}>
    {!embedded&&<span data-login-theme="" style={{display:'contents'}}><ThemeToggle/></span>}
  </div></div>;
}
