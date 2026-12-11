import {browserInstance} from './browserModel';

type Guide = {
 memory:WebAssembly.Memory;
 guide_reset():void;
 guide_input(len:number):number;
 guide_register(nameBytes:number):void;
 guide_featured():void;
 guide_hash():void;
 guide_choose(index:number):void;
 guide_query():number;
 guide_matches():number;
 guide_current():number;
 guide_article(nameLength:number,hasSource:boolean):number;
 guide_article_data():number;
};
const encoder=new TextEncoder();
const create=()=>browserInstance() as unknown as Guide;
let shared:Guide;
function input(engine:Guide,first:string,second=''){
 const a=encoder.encode(first),b=encoder.encode(second);
 const size=a.length+b.length,ptr=engine.guide_input(size);
 const bytes=new Uint8Array(engine.memory.buffer,ptr,size);
 bytes.set(a);bytes.set(b,a.length);
 return a.length;
}

function register(engine:Guide,names:string[],labels:Record<string,string>){
 engine.guide_reset();
 for(const name of names)engine.guide_register(input(engine,name,labels[name]||''));
}
function matches(engine:Guide,query:string){
 input(engine,query);
 const length=engine.guide_query();
 return Array.from(new Uint32Array(engine.memory.buffer,engine.guide_matches(),length));
}
export function guideIndex(names:string[],labels:Record<string,string>){
 const engine=create();
 register(engine,names,labels);
 engine.guide_featured();
 return {
  hash(hash:string){input(engine,hash);engine.guide_hash()},
  choose(i:number){engine.guide_choose(i)},
  current:()=>engine.guide_current(),
  query:(text:string)=>matches(engine,text),
 };
}

export function searchIndicators(names:string[],labels:Record<string,string>,query:string){
 const engine=shared??=create();
 register(engine,names,labels);
 return matches(engine,query).map(i=>names[i]);
}
const decoder=new TextDecoder();
export type GuideBlock={tag:'p'|'strong'|'small'|'a';text:string;href?:string};
export function articleBlocks(name:string,description:string,source?:string):GuideBlock[]{
 const engine=shared??=create();
 const size=engine.guide_article(input(engine,name,description),Boolean(source));
 const ptr=engine.guide_article_data();
 const view=new DataView(engine.memory.buffer,ptr,size);
 const tags=['p','strong','small','a'] as const;
 const blocks:GuideBlock[]=[];
 for(let pos=0;pos<size;){
  const tag=tags[view.getUint8(pos)],length=view.getUint32(pos+1,true);
  pos+=5;
  const text=decoder.decode(new Uint8Array(engine.memory.buffer,ptr+pos,length));
  blocks.push(tag==='a'?{tag,text,href:source}:{tag,text});
  pos+=length;
 }
 return blocks;
}
