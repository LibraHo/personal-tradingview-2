import {DrawingTree} from './DrawingTree';
import {useState} from 'react';
import {folderId} from './drawingGroups';
import {FolderPlus, Pencil, Trash2, FolderOpen, X} from 'lucide-react';
import './drawing-groups.css';

type Props=Omit<Parameters<typeof DrawingTree>[0],"actions">&{
 hidden:boolean;onHidden:(hidden:boolean)=>void;onClear:()=>void;close:()=>void;
};
export function DrawingGroupBar({onClear,hidden,onHidden,close,...tree}:Props){
 const [edit,setEdit]=useState<{id:string;name:string}|null>(null);
 const {groupView:view,onGroup}=tree;
 function save(){
   if(!edit?.name.trim())return;
   onGroup({op:edit.id?'rename':'create',target:edit.id||folderId(),name:edit.name.trim()});
   setEdit(null);
 }
 function actions(id:string){
   const group=view.folders.find(g=>g.id===id)!;
   const scope=group.all?'含全周期':group.periods.join('、');
   return <>
    <button type="button" title="改名" aria-label={'改名 '+group.name} onClick={()=>setEdit({id,name:group.name})}><Pencil size={14}/></button>
    <button type="button" title="解散组并保留画线" aria-label={'解散 '+group.name} onClick={()=>{
      if(group.keys.length&&!window.confirm('解散「'+group.name+'」？全部 '+group.keys.length+' 项画线会保留并移至无分组。'))return;
      onGroup({op:'dissolve',target:id});setEdit(null);
    }}><FolderOpen size={15}/></button>
    <button type="button" className="folder-remove" title="删除整组" aria-label={'删除整组 '+group.name} onClick={()=>{
      if(!window.confirm('删除「'+group.name+'」和组内全部 '+group.keys.length+' 项画线？'+(scope?'涉及 '+scope+'，包括隐藏和其他周期的成员。':'')+'此操作无法撤销。'))return;
      onGroup({op:'delete',target:id});setEdit(null);
    }}><Trash2 size={15}/></button>
   </>;
 }
 return <>
  <div className="drawing-list-heading">
   <button type="button" onClick={()=>setEdit({id:'',name:''})}><FolderPlus size={15}/>新建组</button>
   <button type="button" aria-pressed={hidden} title="当前图表的所有画线" onClick={()=>onHidden(!hidden)}>{hidden?'全部显示':'全部隐藏'}</button>
   <button type="button" className="clear-lines" title="删除当前股票所有周期的画线和分组" onClick={()=>{
     if(!window.confirm('删除 '+view.symbol+' 所有周期的全部画线和分组？包括隐藏画线、未分组画线和空分组。此操作无法撤销。'))return;
     setEdit(null);
     onClear();
   }}>全部删除</button>
   <button type="button" aria-label="关闭画线管理" title="收起" className="drawing-dismiss" onClick={close}><X size={15}/></button>
  </div>
  {edit&&<div className="folder-row">
    <input autoFocus maxLength={64} value={edit.name} aria-label="分组名称" placeholder="分组名称" onChange={e=>setEdit({...edit,name:e.target.value})}
     onKeyDown={e=>{e.stopPropagation();if(e.nativeEvent.isComposing)return;if(e.key==='Enter'){e.preventDefault();save()}if(e.key==='Escape')setEdit(null)}}/>
    <button type="button" disabled={!edit.name.trim()} onClick={save}>保存</button>
    <button type="button" onClick={()=>setEdit(null)}>取消</button>
  </div>}
  {hidden&&<small>当前图表已全部隐藏，单条画线的显隐设置保留。</small>}
  <DrawingTree {...tree} actions={actions}/>
 </>;
}
