type Engine={
 memory:WebAssembly.Memory;
 signal_labels(count:number):number;
 select_signal_labels(width:number,focus:number):number;
 line_points(count:number):number;
 line_path(spacing:number,rx:number,ry:number,stepped:boolean,dash:number):number;
 line_command_count():number;
};

// Synchronous Canvas draws share scratch memory, including across indicators.
const engines=new WeakMap<WebAssembly.Module,Engine>();

export function plotGeometry(module:WebAssembly.Module){
 let engine=engines.get(module);
 if(!engine){
  engine=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as Engine;
  engines.set(module,engine);
 }
 return engine;
}
