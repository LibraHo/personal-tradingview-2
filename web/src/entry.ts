import {marketEntry} from './secureEntry';

const view=marketEntry(location.pathname,new URLSearchParams(location.search),document.documentElement.dataset.marketEntry==='public');
if(view===1){
 void import('./indicatorLibrary').then(({mountGuide})=>mountGuide(document.getElementById('root')!));
}else if(view===2){
 void import('./publicTradeEntry').then(({mountPublicEntry})=>mountPublicEntry(document.getElementById('root')!));
}else{
 void import('./main');
}
