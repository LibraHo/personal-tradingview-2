import type {plotGeometry} from './plotGeometry';

type Color=readonly [number,number,number,number];
type Resolver=(color:string)=>Color|null|undefined;
type Kernel=ReturnType<typeof plotGeometry>;

function cssColor(color:string,custom:Resolver[]):Color{
 const sample=document.createElement('span');
 sample.style.display='none';
 sample.style.color=color;
 document.body.append(sample);
 let computed:string;
 try{computed=getComputedStyle(sample).color}finally{sample.remove()}
 const rgb=/^rgba?\(\s*(\d+),\s*(\d+),\s*(\d+)(?:,\s*([.\d]+))?\)$/.exec(computed);
 if(rgb)return [+rgb[1],+rgb[2],+rgb[3],Number(rgb[4]??1)];
 for(const resolve of custom){
  const result=resolve(color);
  if(result)return result;
 }
 throw Error('Failed to parse color: '+color);
}

export function chartColors(kernel:Kernel,dev:boolean,custom:Resolver[]=[]){
 const cache=new Map<string,Color>();
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 function resolve(color:string):Color{
  const known=cache.get(color);
  if(known)return known;
  const value=/^#[\da-f]{3,8}$/i.test(color)?
   kernel.chart_hex_color(parseInt(color.slice(1),16),color.length-1):-1;
  const rgba:Color=value<0?cssColor(color,custom):
   [value>>>24,(value>>>16)&255,(value>>>8)&255,kernel.chart_css_alpha(value&255)];
  cache.set(color,rgba);
  return rgba;
 }
 return {
  [key('applyAlpha','Y')](value:string,opacity:number){
   if(value==='transparent')return value;
   const [r,g,b,a]=resolve(value);
   return 'rgba('+[r,g,b,a*opacity].join(', ')+')';
  },
  [key('generateContrastColors','G')](value:string){
   const [r,g,b]=resolve(value);
   return {[key('background','Z')]:'rgb('+[r,g,b].join(', ')+')',
    [key('foreground','X')]:kernel.chart_dark_text(r,g,b)?'black':'white'};
  },
  [key('colorStringToGrayscale','J')](value:string){
   const [r,g,b]=resolve(value);
   return kernel.chart_gray(r,g,b);
  },
  [key('gradientColorAtPercent','tt')](start:string,end:string,step:number){
   const a=resolve(start),b=resolve(end);
   const mixed=a.map((v,i)=>kernel.chart_mix(v,b[i],step,i===3));
   return 'rgba('+mixed.join(', ')+')';
  },
 };
}
