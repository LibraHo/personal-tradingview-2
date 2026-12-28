// Presentation only: this switch must never edit the shared indicator settings.
const key='nas-market:macd-layers';
function read(){try{return localStorage.getItem(key)!=='off'}catch{return true}}
let layered=read();
const listeners=new Set<()=>void>();
export const getMacdLayers=()=>layered;
export function listenMacdLayers(fn:()=>void){
 listeners.add(fn);
 return ()=>{listeners.delete(fn)};
}
export function toggleMacdLayers(){
 layered=!layered;
 try{localStorage.setItem(key,layered?'on':'off')}catch{/* private storage */}
 for(const listener of listeners)listener();
}
