import signals from './macd-signals.png';
import second from './macd-second.png';
import './macd-guide.css';

// Target rectangles are in the original 1174 × 267 pane coordinates.
type Example=[label:string,mark:string,color:string,shot:0|1,x:number,y:number,w:number,h:number,note:string];
const examples:Example[]=[
 ['量能虚线','┄','#a1b3c7',0,369,155,61,23,'灰色虚线是量能线，反映平滑后的 OBV 动量。圈里这段仍在零轴下方，但已经开始上升。看它抬头还是回落，就能读懂零轴上的黄灯。'],
 ['零轴黄灯','●','#ffd14e',0,416,109,71,20,'沿零轴排列的小黄点，每个对应一根 K 线。量能虚线比上一根升高超过 0.001 就亮灯。连续亮灯表示连续达标，灯灭也可能只是升幅变小。'],
 ['DIF 快线','━','#74a9ff',0,124,127,44,29,'蓝线是 DIF。圈里蓝线在金线上方，对应的柱子也在零轴上方。两条线离得越远，柱子越长。'],
 ['DEA 慢线','━','#ffc86d',0,130,141,41,27,'金线是 DEA。它把 DIF 的波动平滑了一次，所以这里蓝线已经上行，金线才逐渐跟上。'],
 ['下行变浅','◐','#b8d4ff',1,748,87,53,47,'图中蓝线先转浅，金线随后转浅。勾选「下行时变浅」后，两条线各自和上一根比较，下行变浅，上行或持平恢复原色。'],
 ['柱色深浅','▥','#65cbbf',0,130,85,70,57,'绿柱在零轴上方，红柱在下方。同侧柱缩短时颜色接近白色，说明 DIF 与 DEA 在靠拢。变浅时，柱子仍在原来的一侧。'],
 ['同侧计数','13','#b7c7d9',0,148,69,26,21,'绿柱上方的 13 表示连续第 13 根正柱。这里是 5 分钟图，每根算一次。计数只记录持续时间，不能预告哪一根会反转。'],
 ['低位金叉','＄','#ffc86d',0,529,188,26,25,'钱袋标在 DIF 上穿 DEA 且 DIF 小于 −0.1 的位置。对齐同一列看零轴，能同时核对这根有没有亮黄灯。'],
 ['二次金叉','②','#ffc86d',1,533,72,26,25,'圈中的 ② 是 DEA 上穿零轴后、持续为正期间的第二次金叉。DEA 回到零轴或跌破零轴，就要等下次上穿重新计数。'],
 ['动能转折','☺','#74a9ff',0,448,182,27,26,'笑脸前一根是最近 20 根中最低的负柱，这一根柱值回升。这里 DIF 仍低于 DEA，说明负柱缩短可以早于金叉。随后 10 根内不重复标记。'],
 ['钝化','●','#f0cb60',0,421,180,49,56,'零轴以外、带「底钝化」文字的黄点表示收盘价跌破前低，但 DIF 低点仍守住参考低点。顶钝化看收盘价创新高、DIF 高点未跟上。'],
 ['结构形成','●','#f698dd',0,484,201,65,50,'粉点表示钝化后 DIF 已转向。底钝化后 DIF 转升，标「底结构形成」。顶钝化后 DIF 转降，标「顶结构形成」。'],
 ['钝化消失','●','#67d6a2',1,760,212,67,51,'绿点表示此前的钝化失效。这里黄点后紧接着出现「底钝化消失」，这次没有形成底部结构。顶部同理。'],
 ['背离','●','#96bdff',0,366,206,46,34,'浅蓝点标出底背离的确认位置。两个波谷相比，价格低点更低，DIF 低点却更高。顶背离则是价格高点更高，DIF 高点更低。'],
 ['将交未交','●','#a5cfff',0,194,142,61,35,'图中正柱缩短后又变长，DIF 靠近 DEA 却没有下穿，称为「死叉不死」。负柱缩短后在原侧重新变长，称为「金叉不金」。'],
];

export function macdFigure(){
 const figure=document.createElement('figure');
 figure.className='macd-figure';
 figure.innerHTML=`
  <figcaption><span>SPY · 5 分钟</span>点图例看标记<button type="button" aria-pressed="false">放大截图</button></figcaption>
  <div class="macd-viewport"><div><img width="1174" height="267"/><i aria-hidden="true"></i></div></div>
  <div class="macd-keys" role="group" aria-label="选择图例，定位到截图"></div>
  <p aria-live="polite"></p>`;
 const caption=figure.querySelector('span')!,zoom=figure.querySelector('button')!;
 const viewport=figure.querySelector<HTMLElement>('.macd-viewport')!;
 const img=figure.querySelector('img')!,ring=figure.querySelector('i')!;
 const keys=figure.querySelector('.macd-keys')!,note=figure.querySelector('p')!;

 function center(){
  viewport.scrollLeft=ring.offsetLeft-viewport.clientWidth/2;
 }
 function show(index:number){
  const [label,,,shot,x,y,w,h,text]=examples[index];
  const src=shot?second:signals;
  if(img.getAttribute('src')!==src)img.src=src;
  caption.textContent='SPY · 5 分钟  /  '+(shot?'下行时变浅':'默认线色');
  img.alt='MACD 副图，白圈标出'+label;
  Object.assign(ring.style,{left:x/1174*100+'%',top:y/267*100+'%',width:w/1174*100+'%',height:h/267*100+'%'});
  note.textContent=text;
  buttons.forEach((b,i)=>b.setAttribute('aria-pressed',String(i===index)));
  center();
 }
 const buttons=examples.map(([label,mark,color],i)=>{
  const button=document.createElement('button'),icon=document.createElement('span');
  button.type='button';
  icon.textContent=mark;
  icon.style.color=color;
  icon.setAttribute('aria-hidden','true');
  button.append(icon,label);
  button.onclick=()=>show(i);
  keys.append(button);
  return button;
 });
 zoom.onclick=()=>{
  const large=viewport.classList.toggle('enlarged');
  zoom.textContent=large?'还原截图':'放大截图';
  zoom.setAttribute('aria-pressed',String(large));
  center();
 };
 img.onload=center;
 show(0);
 return figure;
}
