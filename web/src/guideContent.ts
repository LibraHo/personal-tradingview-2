import {advancedCatalog} from './advancedCatalog';
import {tdxCatalog} from './tdxIndicators';
import {articleBlocks} from './indicatorSearch';
import type {GuideBlock} from './indicatorSearch';

export const macdBasics:GuideBlock[]=[
 {tag:'p',text:'默认参数为 12、26、9。DIF 等于收盘价的 12 周期 EMA 减去 26 周期 EMA，DEA 是 DIF 的 9 周期 EMA。柱值为 2 × (DIF − DEA)。'},
 {tag:'p',text:'蓝线 DIF 从下方或相等变为高于金线 DEA，称为金叉。反过来，从上方或相等变为低于 DEA，称为死叉。只碰到还不算交叉。'},
 {tag:'p',text:'默认正柱为绿，负柱为红。同侧柱缩短时变浅，伸长、持平或刚换边时用原色。开启「下行时变浅」后，DIF 和 DEA 各自与上一根比较。下行变浅，上行或持平用原色。'},
];
const macd:GuideBlock[]=[
 {tag:'strong',text:'先看两条线，再看柱子'},
 ...macdBasics,
 {tag:'strong',text:'灰色虚线和黄灯怎么配合看'},
 {tag:'p',text:'收盘价比上一根高，OBV 加上本根成交量。收低则减去，平收保持不变。用 OBV 的 3 周期 EMA 减去 9 周期 EMA，再做一次 3 周期 EMA 平滑，就得到量能动量。'},
 {tag:'p',text:'灰色虚线把动量按最近 100 根的波幅缩放到 DIF 波幅的一半，方便叠在同一张图上。虚线比上一根上升超过 0.001，零轴就亮黄灯。缺少成交量时虚线中断，数据恢复后重新计算。'},
 {tag:'p',text:'看见钱袋或笑脸时，沿同一根 K 线看黄灯，能判断量能动量是否也在回升。黄灯无法证明资金净流入，熄灭也不能说明资金撤出。'},
 {tag:'strong',text:'三个图标和一组数字'},
 {tag:'p',text:'钱袋表示低位金叉，要求金叉当根 DIF < −0.1。② 表示 DEA 上穿零轴后一直为正时的第二次金叉。DEA 触零或转负后计数重置。'},
 {tag:'p',text:'笑脸表示动能转折。含当前柱在内的最近 20 根中，上一根为最低的负柱，当前柱值回升。标出后 10 根内不重复提示。'},
 {tag:'p',text:'斐波那契计数标在同侧连续柱的第 1、2、3、5、8、13、21、34、55 根。触零归零，换边从 1 开始。数字表示当前周期的 K 线根数，在日线图上才表示交易日数。'},
 {tag:'strong',text:'怎样分辨结构、背离和将交未交'},
 {tag:'p',text:'黄点看钝化。以底部为例，从第二根负柱起，收盘价跌破前一负柱段的最低收盘价，DIF 谷值仍不低于参考谷值。若参考前两段中更早的一段，收盘价须同时跌破两段低点。DIF 比较取前两位有效数字。'},
 {tag:'p',text:'粉点看结构形成。底钝化后 DIF 转升，或顶钝化后 DIF 转降，才确认结构。若 DIF 先突破参考极值，或切换柱段仍未确认，绿点表示钝化消失。顶部按相反方向比较高点。'},
 {tag:'p',text:'浅蓝点要看文字。底背离比较两个价格和 DIF 同时出现的波谷，价格创新低而 DIF 抬高。顶背离比较两个波峰，价格创新高而 DIF 降低。波峰和波谷都要比较前后各两根，标记落在后面第二根。'},
 {tag:'p',text:'「死叉不死」和「金叉不金」也用浅蓝点。柱长缩至本轮收缩前峰值的 30% 以内，可以触零，但未换边，随后首次在原侧伸长。正柱是死叉不死，负柱是金叉不金，下一根出现后确认。'},
 {tag:'strong',text:'在哪儿开关'},
 {tag:'p',text:'打开「设置 → 指标管理 → 副图 → MACD」。「副图标记」可单独开关顶部和底部的各类信号、信号文字及交叉读数。勾选「启用扩展」后，可分别开关量能虚线、零轴黄灯、三个图标、计数和「下行时变浅」。'},
 {tag:'small',text:'缩小时图表会省略部分文字和数字，移动十字光标可核对该根读数。最后一根 K 线收线前，数值和标记可能变化。'},
];

export function guideBlocks(name:string){
 if(name==='MACD')return macd;
 if(name==='PRICE_GAP')return [{tag:'p' as const,text:'当前最低价高于前一根最高价为向上跳空，当前最高价低于前一根最低价为向下跳空。按当前图表的可见交易时段计算，影线触及远端视为完全回补。'}];
 return articleBlocks(name,advancedCatalog[name]?.description||'',tdxCatalog[name]?.source);
}
