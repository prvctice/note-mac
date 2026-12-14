/* What Galaxy reads from the instrument's settings (main.js's live object, read through a getter on every use: a
   setup that opens replaces the object), and the simple Pool view's floating toys (pool-ducks.js). */
import type {DoubleFBO, FBO, GalaxyGL, Program} from './gl.js';

export interface GalaxySettings {
  ground: string;
  preset?: string;
  colorMode?: string;
  colorDepth: number;
  colorRange: number;
  exposure: number;
  trails: number;
  size: number;
  drift: number;
  grain: number;
  print: number;
  cloud: number;
  trace: number;
  mono?: boolean;
  glyph?: boolean;
  weather: string;
  weatherIntensity: number;
  ducks?: boolean;
  pet?: string;
}

/** The toys of Galaxy's simple Pool view (?sharedPool=0): a GPU duck or beach ball riding the water. */
export interface PoolDucks {
  readonly kind: string;
  load(): Promise<void>;
  step(dt: number, time: number, velocity: DoubleFBO): void;
  render(time: number, ripple: DoubleFBO, aspect: number, cloud: FBO): void;
  beginDrag(x: number, y: number): boolean;
  moveDrag(x: number, y: number): void;
  endDrag(): void;
  /** The toy's position on the water (null until loaded): the ripple pass rocks the surface under it. */
  readonly surfaceState: FBO | null;
}
export interface PoolDuckApi {
  kind: string;
  gl: WebGL2RenderingContext;
  canvas: HTMLCanvasElement;
  quadVAO: WebGLVertexArrayObject | null;
  createProgram: GalaxyGL['createProgram'];
  createDoubleFBO: GalaxyGL['createDoubleFBO'];
  createFBO: GalaxyGL['createFBO'];
  useProgram(info: Program): void;
  blit: GalaxyGL['blit'];
}
