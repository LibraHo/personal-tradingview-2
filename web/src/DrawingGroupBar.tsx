import {DrawingTree} from './DrawingTree';
import {useState} from 'react';
import {folderId,type GroupProps} from './drawingGroups';
import {FolderPlus, Pencil, Trash2, FolderOpen} from 'lucide-react';
import './drawing-groups.css';

export function DrawingGroupBar({groupView:view,onGroup,filter,select,count,organize,organizing,rows}:GroupProps&{
  filter:string;select:(id:string)=>void;count:number;organizing:boolean;organize:(v:boolean)=>void;rows:Parameters<typeof DrawingTree>[0]["rows"];
}){
 const [edit,setEdit]=useState<{id:string;name:string}|null>(null);
 const group=view.folders.find(g=>g.id===filter);
 const date=(t:number)=>new Date(t*1000).toLocaleString('zh-CN',{timeZone:view.symbol.startsWith('US.')?'America/New_York':'Asia/Shanghai',
   month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 const scope=group?.all?'含全周期':group?.periods.join('、');
 const save=()=>{
   if(!edit?.name.trim())return;
   const id=edit.id||folderId();
   onGroup({op:edit.id?'rename':'create',target:id,name:edit.name.trim()});
   setEdit(null);select(edit.id?id:'*');
 };
 return <div className="drawing-folders">
  <div className="folder-row">
   <button type="button" aria-pressed={organizing} onClick={()=>{setEdit(null);organize(!organizing)}}>{organizing?"完成":"分组"}</button>
   {!organizing&&<select aria-label="筛选画线分组" value={filter} onChange={e=>{setEdit(null);select(e.target.value)}}>
    <option value="*">全部画线</option><option value="">未分组</option>
    {view.folders.map(f=><option key={f.id} value={f.id}>{f.name}（{f.keys.length}）</option>)}
   </select>}
   <button type="button" onClick={()=>setEdit({id:'',name:''})}><FolderPlus size={15}/>新建组</button>
  </div>
  {edit&&<div className="folder-row">
    <input autoFocus maxLength={64} value={edit.name} aria-label="分组名称" placeholder="例如 12 月上旬平台" onChange={e=>setEdit({...edit,name:e.target.value})}
     onKeyDown={e=>{e.stopPropagation();if(e.nativeEvent.isComposing)return;if(e.key==='Enter'){e.preventDefault();save()}if(e.key==='Escape')setEdit(null)}}/>
    <button type="button" disabled={!edit.name.trim()} onClick={save}>保存</button>
    <button type="button" onClick={()=>setEdit(null)}>取消</button>
  </div>}
  {organizing?!view.folders.length?<small>先新建一个组，再移入画线。</small>:<DrawingTree key={view.symbol} rows={rows} groupView={view} onGroup={onGroup}/>:group&&<>
   <div className="folder-caption"><strong>{group.name}</strong><span>本周期 {count} / 全组 {group.keys.length}</span></div>
   {!!group.keys.length&&<small>{view.symbol.startsWith('US.')?'美东':'北京'}时间 · {scope}{group.start&&group.end?' · 端点 '+date(group.start)+' 至 '+date(group.end):''}</small>}
   <div className="folder-actions">
    <button type="button" onClick={()=>setEdit({id:group.id,name:group.name})}><Pencil size={13}/>改名</button>
    <button type="button" onClick={()=>{
      if(group.keys.length&&!window.confirm('解散「'+group.name+'」？全部 '+group.keys.length+' 项画线会保留并移至未分组。'))return;
      onGroup({op:'dissolve',target:group.id});select('*');setEdit(null);
    }}><FolderOpen size={14}/>解散组</button>
    <button type="button" className="folder-remove" onClick={()=>{
      if(!window.confirm('删除「'+group.name+'」和组内全部 '+group.keys.length+' 项画线？'+(scope?'涉及 '+scope+'，包括隐藏和其他周期的成员。':'')+'此操作无法撤销。'))return;
      onGroup({op:'delete',target:group.id});select('*');setEdit(null);
    }}><Trash2 size={14}/>删除整组</button>
   </div>
  </>}
  {!organizing&&filter!=='*'&&count===0&&<small>{group?.keys.length?'该组画线在其他周期。':'本周期没有匹配项。切换到「全部画线」可为单条画线分组。'}</small>}
 </div>
}
