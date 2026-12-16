import {MarkSettings} from './ChartMarks';
import {useLayoutEffect,useRef} from 'react';
import {mountCandleSettings,type Props} from './candleSettingsHost';

export default function CandleSettings(props:Props) {
  const root=useRef<HTMLElement>(null);
  const host=useRef<ReturnType<typeof mountCandleSettings>|null>(null);
  useLayoutEffect(()=>{
    const panel=mountCandleSettings(root.current!,props);
    host.current=panel;
    return ()=>{panel.dispose();host.current=null};
  },[]);
  useLayoutEffect(()=>{host.current?.update(props)},[props]);
  return <><MarkSettings/><section ref={root} className="candle-settings"/></>;
}
