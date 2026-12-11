import {useLayoutEffect,useRef} from 'react';
import {mountApiManagement} from './apiManagementHost';
import './api-management.css';

export default function ApiManagement(){
  const section=useRef<HTMLElement>(null);
  useLayoutEffect(()=>mountApiManagement(section.current!),[]);
  return <section className="api-management" ref={section}/>;
}
