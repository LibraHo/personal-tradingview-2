import './secureChart';
import {indicatorLabels} from './indicatorLabels';
import {tdxAvailable} from './tdxIndicators';
import {guideBlocks} from './guideContent';
import {macdFigure} from './macdGuide';
import {macdObservations} from './macdObservations';
import {macdSearchTerms} from './macdVisibility';
import {templateGuides} from './templateGuides';
import {guideIndex} from './indicatorSearch';
import {createThemeModel} from './themeModel';
import {applyTheme,initialTheme,observeTheme} from './themeSync';
import shell from './indicatorGuideShell.html?raw';
import './theme.css';
import './market-table.css';
import './style.css';
import './controls.css';
import './indicator-library.css';

export function mountGuide(root:HTMLElement){
 const names=Object.keys(indicatorLabels).filter(n=>tdxAvailable(n,'CN')||tdxAvailable(n,'US'));
 const labels={...indicatorLabels};
 const searchLabels={...indicatorLabels};
 labels.MACD='MACD';
 const observationHash='#MACD-observations';
 searchLabels.MACD+=' '+macdSearchTerms+' 指标观察 组合回测 上涨比例';
 for(const [id,entry] of Object.entries(templateGuides)){
  names.push(id);
  labels[id]=entry.title;
  searchLabels[id]=entry.title+' '+entry.keywords;
 }
 const index=guideIndex(names,searchLabels);
 const theme=createThemeModel(initialTheme);
 applyTheme(initialTheme);
 const stopTheme=observeTheme(theme,()=>applyTheme(theme.state().theme));

 document.title='指标说明 · NAS Market';
 root.innerHTML=shell;
 root.querySelector('header a')!.setAttribute('href',location.pathname);
 const input=root.querySelector('input')!;
 const nav=root.querySelector('nav')!;
 const mobile=root.querySelector('select')!;
 const article=root.querySelector('article')!;
 const buttons=names.map((name,i)=>{
  const button=document.createElement('button');
  button.type='button';
  button.textContent=labels[name];
  button.onclick=()=>choose(i);
  return button;
 });
 const options=names.map(name=>new Option(labels[name],name));
 let previous:number[]=[];
 let active=-2;

 function render(){
  const matches=index.query(input.value),current=index.current();
  if(previous.length!==matches.length||matches.some((id,i)=>previous[i]!==id)){
   nav.replaceChildren(...matches.map(i=>buttons[i]));
   mobile.replaceChildren(...matches.map(i=>options[i]));
   previous=matches;
  }
  if(current>=0)mobile.value=names[current];
  if(active===current)return;
  if(active>=0)buttons[active].removeAttribute('aria-current');
  active=current;
  if(matches.length){
   buttons[current].setAttribute('aria-current','page');
   buttons[current].scrollIntoView({block:'nearest'});
   if(!mobile.isConnected)nav.after(mobile);
  }else{mobile.remove()}
  const title=document.createElement('h2');
  title.textContent=current>=0?labels[names[current]]:'没有找到匹配的指标';
  article.replaceChildren(title);
  if(names[current]==='MACD'){
   const link=document.createElement('a');
   link.href=observationHash;link.className='macd-jump';link.textContent='指标观察 ↓';
   article.prepend(link);
   article.append(macdFigure());
  }
  if(current>=0){
   for(const block of templateGuides[names[current]]?.blocks??guideBlocks(names[current])){
    const node=document.createElement(block.tag);
    node.textContent=block.text;
    if(node instanceof HTMLAnchorElement){
     node.href=block.href!;node.target='_blank';node.rel='noreferrer';
    }
    article.append(node);
   }
   if(names[current]==='MACD')article.append(macdObservations());
  }else{
   const clear=document.createElement('button');
   clear.type='button';clear.textContent='清除搜索';
   clear.onclick=()=>{input.value='';render()};
   article.append(clear);
  }
  article.scrollTo(0,0);
 }
 function choose(i:number){
  const hash='#'+names[i];
  if(location.hash!==hash)history.pushState(null,'',hash);
  index.choose(i);
  render();
  article.scrollTo(0,0);
 }
 function sync(){
  input.value='';
  const observation=location.hash===observationHash;
  index.hash(observation?'#MACD':location.hash);
  render();
  if(observation)article.querySelector('.macd-observations')?.scrollIntoView({block:'start'});
  else article.scrollTo(0,0);
 }
 input.oninput=render;
 mobile.onchange=()=>choose(names.indexOf(mobile.value));
 window.addEventListener('hashchange',sync);
 sync();
 return ()=>{window.removeEventListener('hashchange',sync);stopTheme();root.replaceChildren()};
}
