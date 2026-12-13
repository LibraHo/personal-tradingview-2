import {advancedCatalog} from './advancedCatalog';
import {tdxCatalog} from './tdxIndicators';
import {articleBlocks} from './indicatorSearch';

export function guideBlocks(name:string){
 if(name==='PRICE_GAP')return [{tag:'p' as const,text:'当前最低价高于前一根最高价为向上跳空，当前最高价低于前一根最低价为向下跳空。按当前图表的可见交易时段计算，影线触及远端视为完全回补。'}];
 return articleBlocks(name,advancedCatalog[name]?.description||'',tdxCatalog[name]?.source);
}
