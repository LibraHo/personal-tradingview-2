/// <reference types="vite/client" />
import moduleUrl from './wasm/candles.wasm?url';
import type {Bar} from './indicators';

type Engine = {
  append(time:number, open:number, high:number, low:number, close:number):void;
  day_paint(width:number, height:number):void;
  fit():void;
  day_pointer_down(id:number,x:number,y:number):void;
  day_pointer_move(id:number,x:number,y:number,width:number,height:number):void;
  day_pointer_end(id:number,touch:boolean,leave:boolean):boolean;
  day_wheel(width:number,height:number,x:number,dx:number,dy:number,mode:number):void;
};

let compiled:Promise<WebAssembly.Module>|undefined;
export function loadEngine() {
  compiled ??= fetch(moduleUrl).then(async response => {
    if (!response.ok) throw Error('K 线引擎加载失败');
    return WebAssembly.compile(await response.arrayBuffer());
  }).catch(error => { compiled = undefined; throw error });
  return compiled;
}

export async function renderDayCandles(host:HTMLElement, bars:Bar[], formatTime:(time:number)=>string, signal:AbortSignal) {
  const module = await loadEngine();
  if (signal.aborted) return;
  const canvas = document.createElement('canvas');
  canvas.style.cssText = 'display:block;width:100%;height:100%;touch-action:none';
  const ctx = canvas.getContext('2d');
  if (!ctx) throw Error('浏览器无法创建 K 线画布');
  let width = 0, height = 0, frame = 0;
  let ink = '', surface = '';
  const instance = await WebAssembly.instantiate(module, {canvas:{
    rect(kind:number,x:number,y:number,w:number,h:number) {
      ctx.fillStyle = ['rgba(128,140,155,.18)','#26a69a','#ef5350','#8795a8'][kind];
      ctx.fillRect(x,y,w,h);
    },
    label(kind:number,x:number,y:number,value:number) {
      const isTime = kind === 1 || kind === 2;
      const text = isTime ? formatTime(value) : value.toFixed(2);
      const size = ctx.measureText(text).width;
      const left = isTime ? Math.max(0,Math.min(width-size-2,x-size/2)) : x;
      if (kind >= 2) {
        ctx.fillStyle = kind === 4 ? surface : '#475569';
        ctx.fillRect(left-2,y-8,size+4,16);
      }
      ctx.fillStyle = kind === 2 || kind === 3 ? '#ffffff' : ink;
      ctx.fillText(text,left,y);
    }
  }});
  if (signal.aborted) return;
  const engine = instance.exports as unknown as Engine;
  for (const bar of bars) engine.append(bar.time,bar.open,bar.high,bar.low,bar.close);
  engine.fit();
  host.replaceChildren(canvas);
  function paint() {
    frame = 0;
    width = host.clientWidth; height = host.clientHeight;
    if (!ctx || !width || !height) return;
    const dpr = window.devicePixelRatio || 1;
    const bitmapWidth = Math.round(width*dpr), bitmapHeight = Math.round(height*dpr);
    if (canvas.width !== bitmapWidth || canvas.height !== bitmapHeight) {
      canvas.width = bitmapWidth; canvas.height = bitmapHeight;
    }
    ctx.setTransform(bitmapWidth/width,0,0,bitmapHeight/height,0,0);
    ctx.clearRect(0,0,width,height);
    ctx.font = '12px system-ui, sans-serif'; ctx.textBaseline = 'middle';
    const css = getComputedStyle(host);
    ink = css.color; surface = css.getPropertyValue('--panel').trim() || '#64748b';
    engine.day_paint(width,height);
  }
  function redraw() { if (!frame) frame = requestAnimationFrame(paint); }
  function position(event:PointerEvent) {
    const bounds = canvas.getBoundingClientRect();
    return {x:event.clientX-bounds.left,y:event.clientY-bounds.top};
  }
  canvas.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    const {x,y}=position(e);
    engine.day_pointer_down(e.pointerId,x,y);
    canvas.setPointerCapture(e.pointerId);
  }, {signal});
  canvas.addEventListener('pointermove', e => {
    const {x,y}=position(e);
    engine.day_pointer_move(e.pointerId,x,y,width,height);
    redraw();
  }, {signal});
  for (const name of ['pointerup','pointercancel','lostpointercapture','pointerleave'] as const) {
    canvas.addEventListener(name,e=>{
      if(engine.day_pointer_end(e.pointerId,e.pointerType==='touch',name==='pointerleave'))redraw();
    },{signal});
  }
  canvas.addEventListener('wheel',e=>{
    e.preventDefault();
    engine.day_wheel(width,height,e.clientX-canvas.getBoundingClientRect().left,e.deltaX,e.deltaY,e.deltaMode);
    redraw();
  },{passive:false,signal});
  canvas.addEventListener('dblclick',()=>{engine.fit();redraw()},{signal});
  const resize = new ResizeObserver(redraw);
  resize.observe(host);
  const theme = new MutationObserver(redraw);
  theme.observe(document.documentElement,{attributes:true,attributeFilter:['class','data-theme','style']});
  window.addEventListener('resize',redraw,{signal});
  signal.addEventListener('abort',()=>{resize.disconnect();theme.disconnect();cancelAnimationFrame(frame);canvas.remove()},{once:true});
  paint();
}
