import {advancedCatalog} from './advancedCatalog';
import {tdxCatalog} from './tdxIndicators';
import {articleBlocks} from './indicatorSearch';

export function guideBlocks(name:string){
 return articleBlocks(name,advancedCatalog[name]?.description||'',tdxCatalog[name]?.source);
}
