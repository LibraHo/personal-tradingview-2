import {useLayoutEffect,useRef} from 'react';
import {mountDrawingAccess} from './drawingAccess';

export default function DrawingApiPanel(){
  const section=useRef<HTMLElement>(null);
  useLayoutEffect(()=>mountDrawingAccess(section.current!),[]);
  return <section className="drawing-api-access" ref={section}/>;
}
