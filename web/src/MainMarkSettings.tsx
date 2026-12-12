import {useLayoutEffect,useRef} from 'react';
import type {Indicator} from './indicators';
import {mainMarkParams,mountMarkSettings} from './mainMarkSettingsHost';
import './main-marks.css';

export default function MainMarkSettings(props:{indicator:Indicator;onChange:(patch:Partial<Indicator>)=>void}){
  const element=useRef<HTMLDetailsElement>(null),host=useRef<ReturnType<typeof mountMarkSettings>|null>(null);
  const params=mainMarkParams(props.indicator),visible=params!==null;
  useLayoutEffect(()=>{
    if(!element.current || !params)return;
    const panel=mountMarkSettings(element.current,props,params);
    host.current=panel;
    return ()=>{panel.dispose();host.current=null};
  },[visible]);
  useLayoutEffect(()=>{if(params)host.current?.update(props,params)},[props,params]);
  return visible?<details ref={element} className="main-mark-settings"/>:null;
}
