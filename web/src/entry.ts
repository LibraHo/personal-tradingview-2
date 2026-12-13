import {marketEntry} from './secureEntry';

const view=marketEntry(location.pathname,new URLSearchParams(location.search),document.documentElement.dataset.marketEntry==='public');
if(view===4){
 void import('./RouteGuide').then(({mountRoutes})=>mountRoutes(document.getElementById('root')!));
}else if(view===1){
 void import('./indicatorLibrary').then(({mountGuide})=>mountGuide(document.getElementById('root')!));
}else if(view===2){
 void import('./publicTradeEntry').then(({mountPublicEntry})=>mountPublicEntry(document.getElementById('root')!));
}else if(view===3){
 void import('./secureLoginEntry').then(({mountSecureLogin})=>mountSecureLogin(document.getElementById('root')!,
   async auth=>(await import('./main')).mountMain(auth)));
}else{
 void import('./main').then(({mountMain})=>mountMain());
}
