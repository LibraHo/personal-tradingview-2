// Keep the large modules out of JavaScript and let the browser compile while
// downloading. Some older static servers send WASM as application/octet-stream.
export async function loadWasm(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`WASM 加载失败 (HTTP ${response.status})`);
  if (WebAssembly.compileStreaming && response.headers.get('Content-Type') === 'application/wasm') {
    return WebAssembly.compileStreaming(response);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}
