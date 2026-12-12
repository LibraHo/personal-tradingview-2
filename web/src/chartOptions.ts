type Host=Record<string,any>;
export function mergeChartOptions(target:Host,patch:Host){
 for(const [key,value] of Object.entries(patch)){
  if(key==='__proto__'||key==='constructor'||key==='prototype')continue;
  if(value===undefined&&key!=='autoscaleInfoProvider')continue;
  if(Array.isArray(value))target[key]=value.slice();
  else if(value!==null&&typeof value==='object'){
   if(!target[key]||typeof target[key]!=='object')target[key]={};
   mergeChartOptions(target[key],value);
  }else target[key]=value;
 }
}
