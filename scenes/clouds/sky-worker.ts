/* Builds a formation template off the main thread for sky-scene.ts: {kind} in, Template out (arrays transferred). */
import {buildTemplate, templateBuffers, type Formation} from './sky-templates.js';

const me = self as unknown as {onmessage: ((e: MessageEvent) => void) | null; postMessage(m: unknown, t?: Transferable[]): void};
me.onmessage = (e: MessageEvent) => {
  const {kind} = e.data as {kind: Formation};
  const t = buildTemplate(kind, () => performance.now());
  me.postMessage({kind, t}, templateBuffers(t));
};
