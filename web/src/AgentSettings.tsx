import {useLayoutEffect,useRef} from 'react';
import {mountAgentSettings} from './agentSettingsHost';
import './agent-settings.css';

export default function AgentSettings({secureUrl}:{secureUrl:string}){
 const host=useRef<HTMLElement>(null);
 const panel=useRef<ReturnType<typeof mountAgentSettings>|null>(null);
 useLayoutEffect(()=>{
  const mounted=mountAgentSettings(host.current!,secureUrl);
  panel.current=mounted;
  return ()=>{mounted.dispose();panel.current=null};
 },[]);
 useLayoutEffect(()=>{panel.current?.setUrl(secureUrl)},[secureUrl]);
 return <section ref={host} className="ai-settings" aria-labelledby="ai-settings-title"/>;
}
