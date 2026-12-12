import {browserInstance} from './browserModel';

type Field={label:string;hint:string;button:string;kind:string;mode:'numeric'|'text';autocomplete:string;limit:number};
export type OpenDView={
  mode:'disabled'|'public'|'expired'|'active';stage:string;title:string;message:string|null;
  version:string|null;retry:boolean;busy:boolean;error:string;notice:string;picture:string|null;field:Field|null;
};
type Effects={ticket?:number;clear?:boolean;stop?:boolean;accept?:boolean;ready?:boolean;captcha?:boolean;revision?:string;refresh?:boolean};

export function openDPanelModel(){
  const engine=browserInstance() as unknown as {
    opend_panel_shell():number;opend_panel_shell_len():number;memory:WebAssembly.Memory;opend_panel_input(n:number):number;opend_panel_event():number;opend_panel_output():number;
  };
  const encoder=new TextEncoder(),decoder=new TextDecoder();
  const dispatch=(name:string,details:Record<string,unknown>={}):{view:OpenDView;effects:Effects}=>{
    const bytes=encoder.encode(JSON.stringify({name,...details}));
    const input=engine.opend_panel_input(bytes.length);
    new Uint8Array(engine.memory.buffer,input,bytes.length).set(bytes);
    const len=engine.opend_panel_event();
    return JSON.parse(decoder.decode(new Uint8Array(engine.memory.buffer,engine.opend_panel_output(),len)));
  };
  const shell=decoder.decode(new Uint8Array(engine.memory.buffer,engine.opend_panel_shell(),engine.opend_panel_shell_len()));
  return Object.assign(dispatch,{shell});
}
