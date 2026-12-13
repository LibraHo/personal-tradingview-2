import {useState} from 'react';
import {createRoot} from 'react-dom/client';
import {ArrowLeft,BookOpen,Search} from 'lucide-react';
import routes from './routeGuide.json';
import {initialTheme,applyTheme} from './themeSync';
import './style.css';
import './theme.css';
import './controls.css';
import './indicator-library.css';
import './marketAccess.css';

function RouteGuide(){
 const [query,search]=useState('');
 const [group,choose]=useState('全部接口');
 const groups=['全部接口',...new Set(routes.map(r=>r.category))];
 const matches=routes.filter(r=>Object.values(r).join(' ').toLowerCase().includes(query.trim().toLowerCase()));
 const rows=matches.filter(r=>group===groups[0]||r.category===group);
 return <main className="guide-library route-guide">
  <header><h1><BookOpen/>接口目录</h1><a href="?settings=api"><ArrowLeft size={16}/>返回 API 管理</a></header>
  <div className="guide-columns"><aside>
   <label className="guide-query"><Search size={16}/><input type="search" aria-label="搜索接口" placeholder="搜索路径、方法或功能" value={query} onChange={e=>search(e.target.value)}/></label>
   <nav aria-label="接口分类">{groups.map(g=><button key={g} aria-current={group===g?'page':undefined} onClick={()=>choose(g)}>{g} · {g===groups[0]?matches.length:matches.filter(r=>r.category===g).length}</button>)}</nav>
   <select className="guide-mobile-select" aria-label="接口分类" value={group} onChange={e=>choose(e.target.value)}>{groups.map(g=><option key={g}>{g}</option>)}</select>
  </aside><article className="guide-reading" key={group+query}>
   <h2>{group} · {rows.length}</h2>
   <p>查看说明无需登录。调用接口时请按各项权限要求进行认证。</p>
   {rows.map(r=><section key={r.source+r.method+r.path}><code>{r.method} {r.path}</code><div>{r.summary}</div><small>{r.parameters.length?'参数（* 必填） '+r.parameters.join('、'):''}{r.body?' · 需请求体':''}</small><small>{r.source==='https'?'安全服务':'看盘服务'} · {r.auth}</small></section>)}
   {!rows.length&&<p>没有匹配的接口，请更换关键词或分类。</p>}
  </article></div>
 </main>;
}
export function mountRoutes(root:HTMLElement){
 applyTheme(initialTheme);
 document.title='接口目录 · NAS Market';
 createRoot(root).render(<RouteGuide/>);
}
