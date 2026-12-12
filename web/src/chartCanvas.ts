import {bindCanvasElementBitmapSizeTo,size} from 'fancy-canvas';

// Chart surfaces share one layout size. Each bitmap follows the display's
// device-pixel ratio independently, including after a monitor change.
export function chartCanvas(cell:HTMLElement,layer:number,notify:()=>void){
 const canvas=document.createElement('canvas');
 Object.assign(canvas.style,{position:'absolute',top:'0',left:'0',zIndex:String(layer)});
 cell.append(canvas);
 const binding=bindCanvasElementBitmapSizeTo(canvas,{
  type:'device-pixel-content-box',options:{allowResizeObserver:true},
  transform:(bitmap,client)=>size({
   width:Math.max(bitmap.width,client.width),height:Math.max(bitmap.height,client.height),
  }),
 });
 binding.resizeCanvasElement(size({width:16,height:16}));
 binding.subscribeSuggestedBitmapSizeChanged(notify);
 return {
  binding,canvas,
  dispose(){
   binding.unsubscribeSuggestedBitmapSizeChanged(notify);
   binding.dispose();
   canvas.width=canvas.height=0;
   canvas.remove();
  },
 };
}

export function chartLayers(cell:HTMLElement,notify:()=>void){
 const base=chartCanvas(cell,1,notify),overlay=chartCanvas(cell,2,notify);
 return {
  base:base.binding,overlay:overlay.binding,
  bitmap:()=>base.binding.bitmapSize,
  copy(ctx:CanvasRenderingContext2D,x:number,y:number,includeOverlay=false){
   const {width,height}=base.binding.bitmapSize;
   if(width<=0||height<=0)return;
   ctx.drawImage(base.canvas,x,y);
   if(includeOverlay)ctx.drawImage(overlay.canvas,x,y);
  },
  dispose(){overlay.dispose();base.dispose()},
 };
}
