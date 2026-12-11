if(new URLSearchParams(location.search).get('view')==='indicator-guide'){
 void import('./indicatorLibrary').then(({mountGuide})=>mountGuide(document.getElementById('root')!));
}else{
 void import('./main');
}
