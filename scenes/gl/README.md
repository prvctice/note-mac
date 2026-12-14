# scenes/gl — the shared raw WebGL 2 layer

Small and plain on purpose: no framework, nothing a scene cannot read in a minute. Shimmer is the first scene on it.

| File | What it is for |
|---|---|
| `context.ts` | Gets the `webgl2` context with explicit attributes (no antialias, no alpha/depth/stencil; the browser picks the GPU), and the **ledger**: every program, shader, buffer, VAO, texture and framebuffer is created through it, `counts()` reports what is alive (for leak tests), `dispose()` frees all of it. Context lost/restored hooks let a scene rebuild. |
| `program.ts` | Compile and link with readable errors (the info log printed beside numbered source), uniform locations looked up once, `set(name, value)` typed by the program itself. |
| `targets.ts` | A render target (texture + framebuffer), a ping-pong pair, resize that reallocates only on a real change, and the bufferless fullscreen triangle. Format and filter are the caller's choice (RGBA8 nearest by default). |
| `surface.ts` | **The one sizing rule**: backing = CSS box × `min(devicePixelRatio, cap)`, held under a megapixel budget, × quality scale, whole pixels. Reads `devicePixelRatio` at call time (film export overrides it); touches the canvas only when the size changed. |
| `video-frames.ts` | Whether a video has a picture its texture does not hold yet (a new video, a landed seek, a presented frame, else its time moving), so a scene copies it only then. Signal uses it; Shimmer keeps its own stricter rule. |
| `random.ts` | `mulberry32(seed)` for build-time layout, and `hash32(n)` for per-id choices. |

## Rules a scene follows

1. **Time comes from `frame(dt)` only.** The host passes seconds since the previous frame; the scene integrates its own clock. No `performance.now`, `Date`, `Math.random`, timers or `requestAnimationFrame` inside a scene: film export replays scenes frame by frame with a fake clock, and a still must be exactly reproducible.
2. **Everything through the ledger.** No lasting GL object is created with `gl.createX()` directly; `dispose()` must leave `counts()` at zero.
3. **Sizing through `fitSurface`.** Never set `canvas.width/height` anywhere else, never cache `devicePixelRatio`.
4. Draw synchronously inside `frame()`; a scene that is not active does no GPU work.
