/// <reference types="vite/client" />
import moduleUrl from './wasm/candles.wasm?url';
import type {Bar} from './indicators';

type Engine = {
  append(time:number, open:number, high:number, low:number, close:number):void;
  draw(width:number, height:number, x:number, y:number):void;
  fit():void;
  navigate(width:number, x:number, dx:number, factor:number):void;
  scale_price(factor:number):void;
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
  let width = 0, height = 0, cursorX = -1, cursorY = -1, frame = 0;
  let ink = '', surface = '';
  const pointer = new Map<number, {x:number;y:number}>();
  const instance = await WebAssembly.instantiate(module, {canvas:{
    rect(kind:number,x:number,y:number,w:number,h:number) {
      ctx.fillStyle = ['rgba(128,140,155,.18)','#26a69a','#ef5350','#8795a8'][kind];
      const left = Math.max(0,x), top = Math.max(0,y);
      const right = Math.min(width-65,x+w), bottom = Math.min(height-24,y+h);
      if (right>left && bottom>top) ctx.fillRect(left,top,right-left,bottom-top);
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
    engine.draw(width,height,cursorX,cursorY);
  }
  function redraw() { if (!frame) frame = requestAnimationFrame(paint); }
  function position(event:PointerEvent) {
    const bounds = canvas.getBoundingClientRect();
    return {x:event.clientX-bounds.left,y:event.clientY-bounds.top};
  }
  function distance() {
    const [a,b] = pointer.values();
    return b ? Math.hypot(a.x-b.x,a.y-b.y) : 0;
  }
  canvas.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    pointer.set(e.pointerId,position(e)); canvas.setPointerCapture(e.pointerId);
  }, {signal});
  canvas.addEventListener('pointermove', e => {
    const point = position(e), previous = pointer.get(e.pointerId);
    cursorX = point.x; cursorY = point.y;
    if (previous) {
      const before = distance();
      pointer.set(e.pointerId,point);
      const after = distance();
      if (before && after) {
        const [a,b] = pointer.values();
        engine.navigate(width,(a.x+b.x)/2,0,before/after);
      } else if (previous.x >= width-65) {
        engine.scale_price(Math.exp((point.y-previous.y)/110));
      } else if (previous.y >= height-24) {
        engine.navigate(width,previous.x,0,Math.exp((previous.x-point.x)/150));
      } else engine.navigate(width,point.x,point.x-previous.x,1);
    }
    redraw();
  }, {signal});
  for (const name of ['pointerup','pointercancel','lostpointercapture'] as const) {
    canvas.addEventListener(name,e=>{ pointer.delete(e.pointerId); if (e.pointerType === 'touch') {cursorX=cursorY=-1;redraw()} },{signal});
  }
  canvas.addEventListener('pointerleave',()=>{if (!pointer.size) {cursorX=cursorY=-1;redraw()}},{signal});
  canvas.addEventListener('wheel',e=>{
    e.preventDefault();
    let unit=1;
    if (e.deltaMode===1) unit=16;
    if (e.deltaMode===2) unit=height;
    engine.navigate(width,e.clientX-canvas.getBoundingClientRect().left,-e.deltaX*unit,Math.exp(Math.max(-2,Math.min(2,e.deltaY*unit/240))));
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
