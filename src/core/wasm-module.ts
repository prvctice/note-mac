/* A WebAssembly file compiled once per page (docs/web/WEB-SPEED.md, "Latency and recovery details"). Compiled while it downloads
   (WebAssembly.compileStreaming) when the server says application/wasm, which also lets the browser keep the compiled
   code for the next visit; from its bytes otherwise (another type, a browser without it, or one that refuses the
   stream). One compile per address: the app's interface core (src/rust-app.ts) and the web host's song control
   (src/web/host.js) share it, and the web engine's module is compiled here and handed to its worklet. */
const compiled = new Map<string, Promise<WebAssembly.Module>>();

/** The module at `url`, compiled once; `failed(status)` is the error for a download the server refused (a failed
    compile or download is not kept: the next call tries again). */
export function compileWasm(url: URL | string, failed: (status: number) => string): Promise<WebAssembly.Module> {
  const href = String(url);
  let module = compiled.get(href);
  if (!module) {
    module = load(href, failed);
    compiled.set(href, module);
    module.catch(() => { if (compiled.get(href) === module) compiled.delete(href); });
  }
  return module;
}

async function load(href: string, failed: (status: number) => string): Promise<WebAssembly.Module> {
  const get = async (): Promise<Response> => {
    const r = await fetch(href);
    if (!r.ok) throw new Error(failed(r.status));
    return r;
  };
  let response = await get();
  const type = response.headers?.get?.('content-type') || '';
  if (typeof WebAssembly.compileStreaming === 'function' && /^application\/wasm\b/i.test(type)) {
    try {
      return await WebAssembly.compileStreaming(response);
    } catch (error) {
      // A browser that will not stream this response (TypeError) compiles it from its bytes; a file that does not
      // compile (CompileError) is the error.
      if (!(error instanceof TypeError)) throw error;
      response = await get();
    }
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

/** Forget every compile (a test's new page: tests/lib/web-host-rig.mjs). */
export function forgetCompiledWasm(): void {
  compiled.clear();
}
