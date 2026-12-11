import {useLayoutEffect,useRef} from 'react';
import {mountNotificationSettings} from './notificationSettingsHost';
import './notification-settings.css';

export default function NotificationSettings({secureUrl}:{secureUrl:string}){
 const host=useRef<HTMLElement>(null);
 const panel=useRef<ReturnType<typeof mountNotificationSettings>|null>(null);
 useLayoutEffect(()=>{
  const mounted=mountNotificationSettings(host.current!,secureUrl);
  panel.current=mounted;
  return ()=>{mounted.dispose();panel.current=null};
 },[]);
 useLayoutEffect(()=>{panel.current?.setUrl(secureUrl)},[secureUrl]);
 return <section className="notification-settings" aria-label="推送方案" ref={host}/>;
}
