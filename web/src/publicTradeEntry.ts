import {secureEntryOrigin} from './secureEntry';
import {createThemeModel} from './themeModel';
import {applyTheme,initialTheme,observeTheme} from './themeSync';
import './theme.css';
import './style.css';
import './trading.css';

export function mountPublicEntry(root:HTMLElement){
 const data=document.documentElement.dataset;
 const origin=secureEntryOrigin(location.href,false,data.lanOrigin,data.publicOrigin);
 const target=new URL(location.pathname.replace(/\/$/,'')+location.search,origin);
 if(target.origin!==location.origin && target.protocol==='https:'){
  location.replace(target.href);
  return ()=>{};
 }
 const page=document.createElement('main'),section=document.createElement('section');
 page.className='trade-login';
 const heading=document.createElement('h2');heading.textContent='打开安全入口';section.append(heading);
 if(target.origin===location.origin){
  const text=document.createElement('p');
  text.textContent='这个地址的请求到达了只读行情服务。请将安全入口转发到 NAS 的 HTTPS 交易网关，或配置独立的 PUBLIC_TRADING_URL。';
  section.append(text);
 }else{
  const link=document.createElement('a');link.href=target.href;
  link.textContent='继续到 HTTPS '+target.host;section.append(link);
 }
 const back=document.createElement('a');back.href='/';back.textContent='返回行情';
 const footer=document.createElement('p');footer.append(back);section.append(footer);
 page.append(section);root.replaceChildren(page);
 const theme=createThemeModel(initialTheme);
 applyTheme(initialTheme);
 return observeTheme(theme,()=>applyTheme(theme.state().theme));
}
