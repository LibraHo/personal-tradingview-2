import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
const development={
 traverse:'_private__traverseLayout',panes:'_private__paneWidgets',separators:'_private__paneSeparators',
 leftVisible:'_private__isLeftAxisVisible',rightVisible:'_private__isRightAxisVisible',options:'_private__options',
 left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',time:'_private__timeAxisWidget',
 leftStub:'_internal_leftStub',rightStub:'_internal_rightStub',bitmap:'_internal_getBitmapSize',draw:'_internal_drawBitmap',
};
const production:typeof development={
 traverse:'RM',panes:'nM',separators:'sM',leftVisible:'IM',rightVisible:'VM',options:'yn',
 left:'yw',right:'Pw',time:'vM',leftStub:'$w',rightStub:'jw',bitmap:'vv',draw:'mv',
};
export function installChartCapture(host:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 host[f.traverse]=(ctx:CanvasRenderingContext2D|null,top?:boolean)=>{
   const panes=host[f.panes],time=host[f.time];
   kernel.chart_capture_begin(panes.length,host[f.leftVisible](),host[f.rightVisible](),host[f.options].timeScale.visible,ctx!==null);
   try{
     let width=0,height=0;
     for(;;){
       const ptr=kernel.chart_capture_next(width,height);
       const [surface,index,x,y,flags]=new Float64Array(kernel.memory.buffer,ptr,5);
       if(surface<0){
         if(x<0)throw Error('Negative width is not allowed for Size');
         if(y<0)throw Error('Negative height is not allowed for Size');
         return {width:x,height:y};
       }
       let target:Host;
       switch(surface){
         case 0:target=panes[index][f.left]();break;
         case 1:target=panes[index];break;
         case 2:target=panes[index][f.right]();break;
         case 3:target=host[f.separators][index];break;
         case 4:target=time;break;
         case 5:target=time[f.leftStub]();break;
         default:target=time[f.rightStub]();
       }
       if(target===null)throw Error('Value is null');
       if(flags&1)({width,height}=target[f.bitmap]());
       if(flags&4)target[f.draw](ctx,x,y,top);
       else if(flags&2)target[f.draw](ctx,x,y);
     }
   }finally{kernel.chart_capture_end()}
 };
}
