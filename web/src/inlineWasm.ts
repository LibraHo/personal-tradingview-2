// Vite embeds small synchronous modules used before a page's first render.
export function compileInlineWasm(url: string): WebAssembly.Module {
  const binary = atob(url.slice(url.indexOf(',') + 1));
  return new WebAssembly.Module(Uint8Array.from(binary, char => char.charCodeAt(0)));
}
