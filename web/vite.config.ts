import {defineConfig} from 'vite';

// The reference chart is available to browser comparison fixtures and the
// type checker only. Inspect Rollup's graph, including lazy production chunks.
export default defineConfig({
 plugins:[{
  name:'market-chart-runtime',
  apply:'build',
  generateBundle(_,bundle){
   const chunks=Object.values(bundle).filter(item=>item.type==='chunk');
   if(!chunks.some(chunk=>chunk.isEntry&&chunk.facadeModuleId?.endsWith('/index.html')))return;
   for(const chunk of chunks){
    const dependency=Object.keys(chunk.modules).find(id=>id.includes('/node_modules/lightweight-charts/'));
    if(dependency)this.error('Chart runtime dependency in '+chunk.fileName+' from '+dependency);
   }
  },
 }],
});
