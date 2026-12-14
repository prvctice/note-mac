/* Types for the vendored three.js r180 (scenes/shared-pool/vendor/three.module.js, which has no types of its own), as
   the scenes use it. Minimal on purpose: a class or member is here because a scene uses it; add what a scene needs,
   with three's real signature (https://threejs.org/docs), never a guess. The vendored module resolves to these types
   through scenes/shared-pool/vendor/three.module.d.ts. Types only: nothing here is emitted. */

// ---- maths

export declare class Vector2 {
  constructor(x?: number, y?: number);
  x: number; y: number;
  width: number; height: number;
  readonly isVector2: true;
  set(x: number, y: number): this;
  setScalar(scalar: number): this;
  copy(v: Vector2): this;
  clone(): Vector2;
  add(v: Vector2): this;
  addScaledVector(v: Vector2, s: number): this;
  sub(v: Vector2): this;
  subVectors(a: Vector2, b: Vector2): this;
  multiplyScalar(s: number): this;
  divideScalar(s: number): this;
  lerp(v: Vector2, alpha: number): this;
  normalize(): this;
  length(): number;
  lengthSq(): number;
  dot(v: Vector2): number;
  distanceTo(v: Vector2): number;
  negate(): this;
  fromArray(array: ArrayLike<number>, offset?: number): this;
  toArray(array?: number[], offset?: number): number[];
}

export declare class Vector3 {
  constructor(x?: number, y?: number, z?: number);
  x: number; y: number; z: number;
  readonly isVector3: true;
  set(x: number, y: number, z: number): this;
  setScalar(scalar: number): this;
  copy(v: Vector3): this;
  clone(): Vector3;
  add(v: Vector3): this;
  addScalar(s: number): this;
  addVectors(a: Vector3, b: Vector3): this;
  addScaledVector(v: Vector3, s: number): this;
  sub(v: Vector3): this;
  subVectors(a: Vector3, b: Vector3): this;
  multiply(v: Vector3): this;
  multiplyScalar(s: number): this;
  divideScalar(s: number): this;
  applyMatrix3(m: Matrix3): this;
  applyMatrix4(m: Matrix4): this;
  applyQuaternion(q: Quaternion): this;
  project(camera: Camera): this;
  unproject(camera: Camera): this;
  transformDirection(m: Matrix4): this;
  min(v: Vector3): this;
  max(v: Vector3): this;
  clamp(min: Vector3, max: Vector3): this;
  negate(): this;
  dot(v: Vector3): number;
  length(): number;
  lengthSq(): number;
  normalize(): this;
  setLength(length: number): this;
  lerp(v: Vector3, alpha: number): this;
  lerpVectors(v1: Vector3, v2: Vector3, alpha: number): this;
  cross(v: Vector3): this;
  crossVectors(a: Vector3, b: Vector3): this;
  reflect(normal: Vector3): this;
  angleTo(v: Vector3): number;
  distanceTo(v: Vector3): number;
  distanceToSquared(v: Vector3): number;
  setFromMatrixPosition(m: Matrix4): this;
  setFromMatrixColumn(m: Matrix4, index: number): this;
  setFromSphericalCoords(radius: number, phi: number, theta: number): this;
  fromBufferAttribute(attribute: BufferAttribute, index: number): this;
  equals(v: Vector3): boolean;
  fromArray(array: ArrayLike<number>, offset?: number): this;
  toArray(array?: number[], offset?: number): number[];
  toArray<A extends TypedArray>(array: A, offset?: number): A;
}

export declare class Vector4 {
  constructor(x?: number, y?: number, z?: number, w?: number);
  x: number; y: number; z: number; w: number;
  readonly isVector4: true;
  set(x: number, y: number, z: number, w: number): this;
  setScalar(scalar: number): this;
  copy(v: Vector4): this;
  clone(): Vector4;
  multiplyScalar(s: number): this;
  lerp(v: Vector4, alpha: number): this;
  fromArray(array: ArrayLike<number>, offset?: number): this;
  toArray(array?: number[], offset?: number): number[];
}

export declare class Quaternion {
  constructor(x?: number, y?: number, z?: number, w?: number);
  x: number; y: number; z: number; w: number;
  set(x: number, y: number, z: number, w: number): this;
  copy(q: Quaternion): this;
  clone(): Quaternion;
  identity(): this;
  setFromAxisAngle(axis: Vector3, angle: number): this;
  setFromEuler(euler: Euler): this;
  setFromUnitVectors(from: Vector3, to: Vector3): this;
  setFromRotationMatrix(m: Matrix4): this;
  multiply(q: Quaternion): this;
  premultiply(q: Quaternion): this;
  slerp(q: Quaternion, t: number): this;
  invert(): this;
  normalize(): this;
}

export declare class Euler {
  constructor(x?: number, y?: number, z?: number, order?: string);
  x: number; y: number; z: number; order: string;
  set(x: number, y: number, z: number, order?: string): this;
  copy(euler: Euler): this;
  setFromQuaternion(q: Quaternion, order?: string): this;
}

export declare class Matrix3 {
  constructor();
  elements: number[];
  set(n11: number, n12: number, n13: number, n21: number, n22: number, n23: number, n31: number, n32: number, n33: number): this;
  identity(): this;
  copy(m: Matrix3): this;
  setFromMatrix4(m: Matrix4): this;
  getNormalMatrix(m: Matrix4): this;
  invert(): this;
  transpose(): this;
}

export declare class Matrix4 {
  constructor();
  elements: number[];
  set(n11: number, n12: number, n13: number, n14: number, n21: number, n22: number, n23: number, n24: number,
    n31: number, n32: number, n33: number, n34: number, n41: number, n42: number, n43: number, n44: number): this;
  identity(): this;
  copy(m: Matrix4): this;
  clone(): Matrix4;
  multiply(m: Matrix4): this;
  premultiply(m: Matrix4): this;
  multiplyMatrices(a: Matrix4, b: Matrix4): this;
  invert(): this;
  compose(position: Vector3, quaternion: Quaternion, scale: Vector3): this;
  decompose(position: Vector3, quaternion: Quaternion, scale: Vector3): this;
  makeRotationX(theta: number): this;
  makeRotationY(theta: number): this;
  makeRotationZ(theta: number): this;
  makeRotationFromQuaternion(q: Quaternion): this;
  makeRotationAxis(axis: Vector3, angle: number): this;
  makeTranslation(x: number, y: number, z: number): this;
  makeScale(x: number, y: number, z: number): this;
  extractRotation(m: Matrix4): this;
  lookAt(eye: Vector3, target: Vector3, up: Vector3): this;
  fromArray(array: ArrayLike<number>, offset?: number): this;
  toArray(array?: number[], offset?: number): number[];
}

export declare class Color {
  constructor(r?: number | string | Color, g?: number, b?: number);
  r: number; g: number; b: number;
  readonly isColor: true;
  set(color: number | string | Color): this;
  setRGB(r: number, g: number, b: number, colorSpace?: string): this;
  setHSL(h: number, s: number, l: number, colorSpace?: string): this;
  setHex(hex: number, colorSpace?: string): this;
  setScalar(scalar: number): this;
  setStyle(style: string, colorSpace?: string): this;
  getHSL(target: {h: number; s: number; l: number}, colorSpace?: string): {h: number; s: number; l: number};
  getHex(colorSpace?: string): number;
  getHexString(colorSpace?: string): string;
  copy(color: Color): this;
  clone(): Color;
  add(color: Color): this;
  multiply(color: Color): this;
  multiplyScalar(s: number): this;
  lerp(color: Color, alpha: number): this;
  lerpColors(color1: Color, color2: Color, alpha: number): this;
  offsetHSL(h: number, s: number, l: number): this;
  convertSRGBToLinear(): this;
  convertLinearToSRGB(): this;
  equals(color: Color): boolean;
  fromArray(array: ArrayLike<number>, offset?: number): this;
  toArray(array?: number[], offset?: number): number[];
}

export declare class Box2 {
  constructor(min?: Vector2, max?: Vector2);
  min: Vector2; max: Vector2;
  setFromPoints(points: Vector2[]): this;
}

export declare class Box3 {
  constructor(min?: Vector3, max?: Vector3);
  min: Vector3; max: Vector3;
  setFromArray(array: ArrayLike<number>): this;
  setFromObject(object: Object3D, precise?: boolean): this;
  getCenter(target: Vector3): Vector3;
  getSize(target: Vector3): Vector3;
  expandByPoint(point: Vector3): this;
  makeEmpty(): this;
  isEmpty(): boolean;
}

export declare class Sphere {
  constructor(center?: Vector3, radius?: number);
  center: Vector3; radius: number;
}

export declare class Plane {
  constructor(normal?: Vector3, constant?: number);
  normal: Vector3; constant: number;
  set(normal: Vector3, constant: number): this;
  setFromNormalAndCoplanarPoint(normal: Vector3, point: Vector3): this;
  distanceToPoint(point: Vector3): number;
}

export declare class Ray {
  constructor(origin?: Vector3, direction?: Vector3);
  origin: Vector3; direction: Vector3;
  intersectPlane(plane: Plane, target: Vector3): Vector3 | null;
}

export interface Intersection<O extends Object3D = Object3D> {
  distance: number;
  point: Vector3;
  object: O;
  uv?: Vector2;
  instanceId?: number;
  face?: {a: number; b: number; c: number; normal: Vector3} | null;
}

export declare class Raycaster {
  constructor(origin?: Vector3, direction?: Vector3, near?: number, far?: number);
  ray: Ray;
  near: number; far: number;
  set(origin: Vector3, direction: Vector3): void;
  setFromCamera(coords: Vector2, camera: Camera): void;
  intersectObject<O extends Object3D = Object3D>(object: Object3D, recursive?: boolean, intersects?: Intersection<O>[]): Intersection<O>[];
  intersectObjects<O extends Object3D = Object3D>(objects: Object3D[], recursive?: boolean, intersects?: Intersection<O>[]): Intersection<O>[];
}

export declare namespace MathUtils {
  function clamp(value: number, min: number, max: number): number;
  function lerp(x: number, y: number, t: number): number;
  function smoothstep(x: number, min: number, max: number): number;
  function degToRad(degrees: number): number;
  function radToDeg(radians: number): number;
}

// ---- scene graph

export declare class EventDispatcher {
  addEventListener(type: string, listener: (event: {type: string; target: unknown}) => void): void;
  removeEventListener(type: string, listener: (event: {type: string; target: unknown}) => void): void;
  dispatchEvent(event: {type: string; [key: string]: unknown}): void;
}

export declare class Layers {
  set(layer: number): void;
  enable(layer: number): void;
  disable(layer: number): void;
}

export declare class Object3D extends EventDispatcher {
  constructor();
  readonly isObject3D: true;
  name: string;
  type: string;
  parent: Object3D | null;
  children: Object3D[];
  up: Vector3;
  readonly position: Vector3;
  readonly rotation: Euler;
  readonly quaternion: Quaternion;
  readonly scale: Vector3;
  matrix: Matrix4;
  matrixWorld: Matrix4;
  matrixAutoUpdate: boolean;
  matrixWorldNeedsUpdate: boolean;
  layers: Layers;
  visible: boolean;
  castShadow: boolean;
  receiveShadow: boolean;
  frustumCulled: boolean;
  renderOrder: number;
  userData: Record<string, unknown>;
  onBeforeRender: (renderer: WebGLRenderer, scene: Scene, camera: Camera, geometry: BufferGeometry, material: Material, group: unknown) => void;
  add(...objects: Object3D[]): this;
  remove(...objects: Object3D[]): this;
  removeFromParent(): this;
  attach(object: Object3D): this;
  clear(): this;
  getObjectByName(name: string): Object3D | undefined;
  getWorldPosition(target: Vector3): Vector3;
  getWorldQuaternion(target: Quaternion): Quaternion;
  getWorldDirection(target: Vector3): Vector3;
  lookAt(vector: Vector3): void;
  lookAt(x: number, y: number, z: number): void;
  rotateOnWorldAxis(axis: Vector3, angle: number): this;
  rotateX(angle: number): this;
  rotateY(angle: number): this;
  rotateZ(angle: number): this;
  translateX(distance: number): this;
  translateY(distance: number): this;
  translateZ(distance: number): this;
  localToWorld(vector: Vector3): Vector3;
  worldToLocal(vector: Vector3): Vector3;
  traverse(callback: (object: Object3D) => void): void;
  traverseVisible(callback: (object: Object3D) => void): void;
  updateMatrix(): void;
  updateMatrixWorld(force?: boolean): void;
  updateWorldMatrix(updateParents: boolean, updateChildren: boolean): void;
  clone(recursive?: boolean): this;
  copy(object: Object3D, recursive?: boolean): this;
}

export declare class Group extends Object3D {
  constructor();
  readonly isGroup: true;
}

export declare class Fog {
  constructor(color: number | string | Color, near?: number, far?: number);
  color: Color; near: number; far: number;
}
export declare class FogExp2 {
  constructor(color: number | string | Color, density?: number);
  color: Color; density: number;
}

export declare class Scene extends Object3D {
  constructor();
  readonly isScene: true;
  background: Color | Texture | null;
  environment: Texture | null;
  fog: Fog | FogExp2 | null;
  overrideMaterial: Material | null;
  backgroundIntensity: number;
  environmentIntensity: number;
  backgroundRotation: Euler;
  environmentRotation: Euler;
}

export declare class Mesh<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Object3D {
  constructor(geometry?: G, material?: M);
  readonly isMesh: true;
  geometry: G;
  material: M;
  morphTargetInfluences?: number[];
}

export declare class InstancedMesh<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Mesh<G, M> {
  constructor(geometry: G | undefined, material: M | undefined, count: number);
  readonly isInstancedMesh: true;
  count: number;
  instanceMatrix: InstancedBufferAttribute;
  instanceColor: InstancedBufferAttribute | null;
  setMatrixAt(index: number, matrix: Matrix4): void;
  getMatrixAt(index: number, matrix: Matrix4): void;
  setColorAt(index: number, color: Color): void;
  getColorAt(index: number, color: Color): void;
  computeBoundingSphere(): void;
  dispose(): this;
}

export declare class SkinnedMesh<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Mesh<G, M> {
  readonly isSkinnedMesh: true;
  skeleton: Skeleton;
}

export declare class Skeleton {
  constructor(bones?: Object3D[], boneInverses?: Matrix4[]);
  bones: Object3D[];
  dispose(): void;
}

export declare class Points<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Object3D {
  constructor(geometry?: G, material?: M);
  readonly isPoints: true;
  geometry: G;
  material: M;
}

export declare class Line<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Object3D {
  constructor(geometry?: G, material?: M);
  readonly isLine: true;
  geometry: G;
  material: M;
}
export declare class LineSegments<G extends BufferGeometry = BufferGeometry, M extends Material | Material[] = Material | Material[]> extends Line<G, M> {
  readonly isLineSegments: true;
}

// ---- cameras

export declare class Camera extends Object3D {
  constructor();
  readonly isCamera: true;
  matrixWorldInverse: Matrix4;
  projectionMatrix: Matrix4;
  projectionMatrixInverse: Matrix4;
}

export declare class PerspectiveCamera extends Camera {
  constructor(fov?: number, aspect?: number, near?: number, far?: number);
  readonly isPerspectiveCamera: true;
  fov: number; aspect: number; near: number; far: number; zoom: number;
  updateProjectionMatrix(): void;
  setViewOffset(fullWidth: number, fullHeight: number, x: number, y: number, width: number, height: number): void;
  clearViewOffset(): void;
}

export declare class OrthographicCamera extends Camera {
  constructor(left?: number, right?: number, top?: number, bottom?: number, near?: number, far?: number);
  readonly isOrthographicCamera: true;
  left: number; right: number; top: number; bottom: number; near: number; far: number; zoom: number;
  updateProjectionMatrix(): void;
}

// ---- lights

export declare class LightShadow {
  camera: Camera & {left: number; right: number; top: number; bottom: number; near: number; far: number; updateProjectionMatrix(): void};
  bias: number;
  normalBias: number;
  radius: number;
  blurSamples: number;
  mapSize: Vector2;
  map: WebGLRenderTarget | null;
  needsUpdate: boolean;
  autoUpdate: boolean;
}

export declare class Light extends Object3D {
  constructor(color?: number | string | Color, intensity?: number);
  readonly isLight: true;
  color: Color;
  intensity: number;
  dispose(): void;
}

export declare class AmbientLight extends Light {
  constructor(color?: number | string | Color, intensity?: number);
}

export declare class HemisphereLight extends Light {
  constructor(skyColor?: number | string | Color, groundColor?: number | string | Color, intensity?: number);
  readonly isHemisphereLight: true;
  groundColor: Color;
}

export declare class DirectionalLight extends Light {
  constructor(color?: number | string | Color, intensity?: number);
  target: Object3D;
  shadow: LightShadow;
}

export declare class PointLight extends Light {
  constructor(color?: number | string | Color, intensity?: number, distance?: number, decay?: number);
  distance: number;
  decay: number;
  shadow: LightShadow;
}

export declare class SpotLight extends Light {
  constructor(color?: number | string | Color, intensity?: number, distance?: number, angle?: number, penumbra?: number, decay?: number);
  target: Object3D;
  distance: number; angle: number; penumbra: number; decay: number;
  shadow: LightShadow;
}

// ---- geometry

export type TypedArray = Float32Array | Uint32Array | Uint16Array | Uint8Array | Int32Array | Int16Array | Int8Array | Uint8ClampedArray;

export declare class BufferAttribute {
  constructor(array: TypedArray, itemSize: number, normalized?: boolean);
  readonly isBufferAttribute: true;
  name: string;
  array: TypedArray;
  itemSize: number;
  readonly count: number;
  normalized: boolean;
  usage: number;
  needsUpdate: boolean;
  version: number;
  updateRanges: Array<{start: number; count: number}>;
  setUsage(usage: number): this;
  addUpdateRange(start: number, count: number): void;
  clearUpdateRanges(): void;
  getX(index: number): number; getY(index: number): number; getZ(index: number): number; getW(index: number): number;
  setX(index: number, x: number): this; setY(index: number, y: number): this; setZ(index: number, z: number): this;
  setXY(index: number, x: number, y: number): this;
  setXYZ(index: number, x: number, y: number, z: number): this;
  setXYZW(index: number, x: number, y: number, z: number, w: number): this;
  set(value: ArrayLike<number>, offset?: number): this;
  clone(): this;
  copy(source: BufferAttribute): this;
}
export declare class Float32BufferAttribute extends BufferAttribute {
  constructor(array: ArrayLike<number> | number, itemSize: number, normalized?: boolean);
  array: Float32Array;
}
export declare class InstancedBufferAttribute extends BufferAttribute {
  constructor(array: TypedArray, itemSize: number, normalized?: boolean, meshPerAttribute?: number);
  meshPerAttribute: number;
}

export interface GeometryGroup { start: number; count: number; materialIndex?: number }

export declare class BufferGeometry extends EventDispatcher {
  constructor();
  readonly isBufferGeometry: true;
  name: string;
  index: BufferAttribute | null;
  attributes: Record<string, BufferAttribute>;
  morphAttributes: Record<string, BufferAttribute[]>;
  groups: GeometryGroup[];
  boundingBox: Box3 | null;
  boundingSphere: Sphere | null;
  drawRange: {start: number; count: number};
  userData: Record<string, unknown>;
  getIndex(): BufferAttribute | null;
  setIndex(index: BufferAttribute | number[] | null): this;
  getAttribute(name: string): BufferAttribute;
  setAttribute(name: string, attribute: BufferAttribute): this;
  deleteAttribute(name: string): this;
  hasAttribute(name: string): boolean;
  addGroup(start: number, count: number, materialIndex?: number): void;
  clearGroups(): void;
  setDrawRange(start: number, count: number): void;
  setFromPoints(points: Array<Vector2 | Vector3>): this;
  applyMatrix4(matrix: Matrix4): this;
  applyQuaternion(q: Quaternion): this;
  rotateX(angle: number): this;
  rotateY(angle: number): this;
  rotateZ(angle: number): this;
  translate(x: number, y: number, z: number): this;
  scale(x: number, y: number, z: number): this;
  center(): this;
  computeBoundingBox(): void;
  computeBoundingSphere(): void;
  computeVertexNormals(): void;
  toNonIndexed(): BufferGeometry;
  clone(): this;
  copy(source: BufferGeometry): this;
  dispose(): void;
}

export declare class PlaneGeometry extends BufferGeometry {
  constructor(width?: number, height?: number, widthSegments?: number, heightSegments?: number);
}
export declare class BoxGeometry extends BufferGeometry {
  constructor(width?: number, height?: number, depth?: number, widthSegments?: number, heightSegments?: number, depthSegments?: number);
}
export declare class SphereGeometry extends BufferGeometry {
  constructor(radius?: number, widthSegments?: number, heightSegments?: number, phiStart?: number, phiLength?: number, thetaStart?: number, thetaLength?: number);
}
export declare class IcosahedronGeometry extends BufferGeometry {
  constructor(radius?: number, detail?: number);
}
export declare class CylinderGeometry extends BufferGeometry {
  constructor(radiusTop?: number, radiusBottom?: number, height?: number, radialSegments?: number, heightSegments?: number, openEnded?: boolean, thetaStart?: number, thetaLength?: number);
}

export declare class Curve<V extends Vector2 | Vector3 = Vector2 | Vector3> {
  getPoint(t: number, optionalTarget?: V): V;
  getPoints(divisions?: number): V[];
  getSpacedPoints(divisions?: number): V[];
  getLength(): number;
}
export declare class CatmullRomCurve3 extends Curve<Vector3> {
  constructor(points?: Vector3[], closed?: boolean, curveType?: string, tension?: number);
  points: Vector3[];
  closed: boolean;
}
export declare class Path extends Curve<Vector2> {
  constructor(points?: Vector2[]);
  /** From CurvePath (Path's base in three): the path's segments, and closePath() joining its end to its start. */
  curves: Curve<Vector2>[];
  closePath(): this;
  moveTo(x: number, y: number): this;
  lineTo(x: number, y: number): this;
  quadraticCurveTo(cpX: number, cpY: number, x: number, y: number): this;
  bezierCurveTo(cp1X: number, cp1Y: number, cp2X: number, cp2Y: number, x: number, y: number): this;
  arc(x: number, y: number, radius: number, startAngle: number, endAngle: number, clockwise?: boolean): this;
  absarc(x: number, y: number, radius: number, startAngle: number, endAngle: number, clockwise?: boolean): this;
  ellipse(x: number, y: number, xRadius: number, yRadius: number, startAngle: number, endAngle: number, clockwise?: boolean, rotation?: number): this;
  absellipse(x: number, y: number, xRadius: number, yRadius: number, startAngle: number, endAngle: number, clockwise?: boolean, rotation?: number): this;
}
export declare class Shape extends Path {
  constructor(points?: Vector2[]);
  holes: Path[];
}
export interface ExtrudeGeometryOptions {
  curveSegments?: number; steps?: number; depth?: number;
  bevelEnabled?: boolean; bevelThickness?: number; bevelSize?: number; bevelOffset?: number; bevelSegments?: number;
  extrudePath?: Curve<Vector3>;
}
export declare class ExtrudeGeometry extends BufferGeometry {
  constructor(shapes?: Shape | Shape[], options?: ExtrudeGeometryOptions);
}
export declare class TubeGeometry extends BufferGeometry {
  constructor(path?: Curve<Vector3>, tubularSegments?: number, radius?: number, radialSegments?: number, closed?: boolean);
}

// ---- textures and targets

export interface ImageLike { width: number; height: number }

export declare class Texture extends EventDispatcher {
  constructor(image?: unknown, mapping?: number, wrapS?: number, wrapT?: number, magFilter?: number, minFilter?: number, format?: number, type?: number, anisotropy?: number, colorSpace?: string);
  readonly isTexture: true;
  image: unknown;
  mapping: number;
  wrapS: number; wrapT: number;
  magFilter: number; minFilter: number;
  format: number; type: number;
  anisotropy: number;
  colorSpace: string;
  generateMipmaps: boolean;
  flipY: boolean;
  premultiplyAlpha: boolean;
  offset: Vector2; repeat: Vector2; center: Vector2; rotation: number;
  needsUpdate: boolean;
  userData: Record<string, unknown>;
  clone(): this;
  dispose(): void;
}
export declare class CanvasTexture extends Texture {
  constructor(canvas: HTMLCanvasElement | OffscreenCanvas, mapping?: number, wrapS?: number, wrapT?: number, magFilter?: number, minFilter?: number, format?: number, type?: number, anisotropy?: number);
  image: HTMLCanvasElement | OffscreenCanvas;
}
export declare class DataTexture extends Texture {
  constructor(data?: TypedArray | null, width?: number, height?: number, format?: number, type?: number, mapping?: number, wrapS?: number, wrapT?: number, magFilter?: number, minFilter?: number, anisotropy?: number, colorSpace?: string);
  image: {data: TypedArray; width: number; height: number};
}
export declare class Data3DTexture extends Texture {
  constructor(data?: TypedArray | null, width?: number, height?: number, depth?: number);
  image: {data: TypedArray; width: number; height: number; depth: number};
  wrapR: number;
}
export declare class DepthTexture extends Texture {
  constructor(width: number, height: number, type?: number, mapping?: number, wrapS?: number, wrapT?: number, magFilter?: number, minFilter?: number, anisotropy?: number, format?: number);
}

export interface RenderTargetOptions {
  wrapS?: number; wrapT?: number; magFilter?: number; minFilter?: number;
  format?: number; type?: number; anisotropy?: number; colorSpace?: string;
  depthBuffer?: boolean; stencilBuffer?: boolean; resolveDepthBuffer?: boolean;
  generateMipmaps?: boolean; depthTexture?: DepthTexture | null; samples?: number; count?: number;
}
export declare class WebGLRenderTarget extends EventDispatcher {
  constructor(width?: number, height?: number, options?: RenderTargetOptions);
  readonly isWebGLRenderTarget: true;
  width: number; height: number;
  texture: Texture;
  textures: Texture[];
  depthTexture: DepthTexture | null;
  depthBuffer: boolean;
  samples: number;
  setSize(width: number, height: number, depth?: number): void;
  clone(): this;
  copy(source: WebGLRenderTarget): this;
  dispose(): void;
}

export declare class LoadingManager {
  constructor(onLoad?: () => void, onProgress?: (url: string, loaded: number, total: number) => void, onError?: (url: string) => void);
  onLoad?: () => void;
  onError?: (url: string) => void;
}
export declare class Loader<T = unknown> {
  constructor(manager?: LoadingManager);
  manager: LoadingManager;
  path: string;
  setPath(path: string): this;
  load(url: string, onLoad?: (data: T) => void, onProgress?: (event: ProgressEvent) => void, onError?: (err: unknown) => void): unknown;
  loadAsync(url: string, onProgress?: (event: ProgressEvent) => void): Promise<T>;
}
export declare class TextureLoader extends Loader<Texture> {
  constructor(manager?: LoadingManager);
  load(url: string, onLoad?: (texture: Texture) => void, onProgress?: (event: ProgressEvent) => void, onError?: (err: unknown) => void): Texture;
}

export declare class PMREMGenerator {
  constructor(renderer: WebGLRenderer);
  fromScene(scene: Scene, sigma?: number, near?: number, far?: number, options?: {size?: number; position?: Vector3}): WebGLRenderTarget;
  fromEquirectangular(equirectangular: Texture, renderTarget?: WebGLRenderTarget | null): WebGLRenderTarget;
  compileEquirectangularShader(): void;
  dispose(): void;
}

// ---- materials

export interface IUniform<V = unknown> { value: V }
export type Uniforms = Record<string, IUniform>;

/** What onBeforeCompile hands a material's program (three's WebGLProgramParametersWithUniforms, as the scenes use it). */
export interface ShaderSource { uniforms: Uniforms; vertexShader: string; fragmentShader: string; defines?: Record<string, unknown> }

export interface MaterialParameters {
  name?: string; transparent?: boolean; opacity?: number; side?: number; visible?: boolean;
  depthTest?: boolean; depthWrite?: boolean; colorWrite?: boolean; toneMapped?: boolean; fog?: boolean;
  blending?: number; blendSrc?: number; blendDst?: number; blendEquation?: number;
  blendSrcAlpha?: number | null; blendDstAlpha?: number | null; blendEquationAlpha?: number | null;
  premultipliedAlpha?: boolean; alphaTest?: number; dithering?: boolean;
  polygonOffset?: boolean; polygonOffsetFactor?: number; polygonOffsetUnits?: number;
  vertexColors?: boolean; clippingPlanes?: Plane[] | null; clipShadows?: boolean; shadowSide?: number | null;
  userData?: Record<string, unknown>;
}

export declare class Material extends EventDispatcher {
  constructor();
  readonly isMaterial: true;
  name: string; type: string;
  transparent: boolean; opacity: number; side: number; visible: boolean;
  depthTest: boolean; depthWrite: boolean; colorWrite: boolean; toneMapped: boolean;
  blending: number; blendSrc: number; blendDst: number; blendEquation: number;
  blendSrcAlpha: number | null; blendDstAlpha: number | null; blendEquationAlpha: number | null;
  premultipliedAlpha: boolean; alphaTest: number; dithering: boolean;
  polygonOffset: boolean; polygonOffsetFactor: number; polygonOffsetUnits: number;
  vertexColors: boolean; clippingPlanes: Plane[] | null;
  needsUpdate: boolean;
  version: number;
  userData: Record<string, unknown>;
  onBeforeCompile: (shader: ShaderSource, renderer: WebGLRenderer) => void;
  customProgramCacheKey: () => string;
  setValues(values: MaterialParameters): void;
  clone(): this;
  copy(material: Material): this;
  dispose(): void;
}

export interface ShaderMaterialParameters<U extends Uniforms = Uniforms> extends MaterialParameters {
  uniforms?: U;
  vertexShader?: string;
  fragmentShader?: string;
  defines?: Record<string, unknown>;
  glslVersion?: string | null;
  wireframe?: boolean;
  lights?: boolean;
  extensions?: {clipCullDistance?: boolean; multiDraw?: boolean};
}
export declare class ShaderMaterial<U extends Uniforms = Uniforms> extends Material {
  constructor(parameters?: ShaderMaterialParameters<U>);
  readonly isShaderMaterial: true;
  uniforms: U;
  vertexShader: string;
  fragmentShader: string;
  defines: Record<string, unknown>;
  glslVersion: string | null;
  wireframe: boolean;
  lights: boolean;
}
export declare class RawShaderMaterial<U extends Uniforms = Uniforms> extends ShaderMaterial<U> {
  constructor(parameters?: ShaderMaterialParameters<U>);
}

type ColorInput = number | string | Color;
export interface MeshBasicMaterialParameters extends MaterialParameters {
  color?: ColorInput; map?: Texture | null; alphaMap?: Texture | null; envMap?: Texture | null; wireframe?: boolean;
}
export declare class MeshBasicMaterial extends Material {
  constructor(parameters?: MeshBasicMaterialParameters);
  color: Color; map: Texture | null; alphaMap: Texture | null; envMap: Texture | null; wireframe: boolean;
}
export interface MeshStandardMaterialParameters extends MaterialParameters {
  color?: ColorInput; roughness?: number; metalness?: number; map?: Texture | null;
  emissive?: ColorInput; emissiveIntensity?: number; emissiveMap?: Texture | null;
  envMap?: Texture | null; envMapIntensity?: number; normalMap?: Texture | null; roughnessMap?: Texture | null;
  metalnessMap?: Texture | null; alphaMap?: Texture | null; aoMap?: Texture | null; flatShading?: boolean; wireframe?: boolean;
  bumpMap?: Texture | null; bumpScale?: number;
}
export declare class MeshStandardMaterial extends Material {
  constructor(parameters?: MeshStandardMaterialParameters);
  readonly isMeshStandardMaterial: true;
  color: Color; roughness: number; metalness: number; map: Texture | null;
  emissive: Color; emissiveIntensity: number; emissiveMap: Texture | null;
  envMap: Texture | null; envMapIntensity: number; normalMap: Texture | null; roughnessMap: Texture | null;
  metalnessMap: Texture | null; alphaMap: Texture | null; aoMap: Texture | null; flatShading: boolean; wireframe: boolean;
  bumpMap: Texture | null; bumpScale: number;
}
export interface MeshPhysicalMaterialParameters extends MeshStandardMaterialParameters {
  clearcoat?: number; clearcoatRoughness?: number; transmission?: number; thickness?: number; ior?: number;
  sheen?: number; sheenColor?: ColorInput; sheenRoughness?: number; iridescence?: number; iridescenceIOR?: number;
  specularIntensity?: number; specularColor?: ColorInput; attenuationColor?: ColorInput; attenuationDistance?: number;
  dispersion?: number; reflectivity?: number;
}
export declare class MeshPhysicalMaterial extends MeshStandardMaterial {
  constructor(parameters?: MeshPhysicalMaterialParameters);
  readonly isMeshPhysicalMaterial: true;
  clearcoat: number; clearcoatRoughness: number; transmission: number; thickness: number; ior: number;
  sheen: number; sheenColor: Color; sheenRoughness: number; iridescence: number; iridescenceIOR: number;
  specularIntensity: number; specularColor: Color; attenuationColor: Color; attenuationDistance: number;
  dispersion: number; reflectivity: number;
}
export interface MeshDepthMaterialParameters extends MaterialParameters { depthPacking?: number }
export declare class MeshDepthMaterial extends Material {
  constructor(parameters?: MeshDepthMaterialParameters);
  depthPacking: number;
}
export interface LineBasicMaterialParameters extends MaterialParameters { color?: ColorInput; linewidth?: number }
export declare class LineBasicMaterial extends Material {
  constructor(parameters?: LineBasicMaterialParameters);
  color: Color; linewidth: number;
}
export interface PointsMaterialParameters extends MaterialParameters { color?: ColorInput; size?: number; sizeAttenuation?: boolean; map?: Texture | null }
export declare class PointsMaterial extends Material {
  constructor(parameters?: PointsMaterialParameters);
  color: Color; size: number; sizeAttenuation: boolean; map: Texture | null;
}

/** three's GLSL chunk library (ShaderChunk.common, .tonemapping_fragment, …). */
export declare const ShaderChunk: Record<string, string>;

// ---- renderer

export interface WebGLRendererParameters {
  canvas?: HTMLCanvasElement | OffscreenCanvas; context?: WebGLRenderingContext | WebGL2RenderingContext;
  alpha?: boolean; antialias?: boolean; depth?: boolean; stencil?: boolean; premultipliedAlpha?: boolean;
  preserveDrawingBuffer?: boolean; powerPreference?: WebGLPowerPreference; failIfMajorPerformanceCaveat?: boolean;
  logarithmicDepthBuffer?: boolean; reverseDepthBuffer?: boolean; precision?: string;
}
export interface WebGLInfo {
  autoReset: boolean;
  memory: {geometries: number; textures: number};
  render: {frame: number; calls: number; triangles: number; points: number; lines: number};
  programs: unknown[] | null;
  reset(): void;
}
export interface WebGLShadowMap { enabled: boolean; autoUpdate: boolean; needsUpdate: boolean; type: number }
export interface WebGLCapabilities { isWebGL2: boolean; maxTextureSize: number; maxSamples: number; precision: string; getMaxAnisotropy(): number }

export declare class WebGLRenderer {
  constructor(parameters?: WebGLRendererParameters);
  readonly domElement: HTMLCanvasElement;
  autoClear: boolean; autoClearColor: boolean; autoClearDepth: boolean; autoClearStencil: boolean;
  sortObjects: boolean;
  clippingPlanes: Plane[];
  localClippingEnabled: boolean;
  outputColorSpace: string;
  toneMapping: number;
  toneMappingExposure: number;
  shadowMap: WebGLShadowMap;
  info: WebGLInfo;
  capabilities: WebGLCapabilities;
  getContext(): WebGL2RenderingContext;
  getPixelRatio(): number;
  setPixelRatio(value: number): void;
  getSize(target: Vector2): Vector2;
  setSize(width: number, height: number, updateStyle?: boolean): void;
  getDrawingBufferSize(target: Vector2): Vector2;
  setViewport(x: number | Vector4, y?: number, width?: number, height?: number): void;
  setScissor(x: number | Vector4, y?: number, width?: number, height?: number): void;
  setScissorTest(boolean: boolean): void;
  getClearColor(target: Color): Color;
  setClearColor(color: ColorInput, alpha?: number): void;
  getClearAlpha(): number;
  setClearAlpha(alpha: number): void;
  clear(color?: boolean, depth?: boolean, stencil?: boolean): void;
  clearColor(): void;
  clearDepth(): void;
  clearStencil(): void;
  getRenderTarget(): WebGLRenderTarget | null;
  setRenderTarget(renderTarget: WebGLRenderTarget | null, activeCubeFace?: number, activeMipmapLevel?: number): void;
  render(scene: Object3D, camera: Camera): void;
  compile(scene: Object3D, camera: Camera, targetScene?: Scene | null): Set<Material>;
  compileAsync(scene: Object3D, camera: Camera, targetScene?: Scene | null): Promise<Object3D>;
  readRenderTargetPixels(renderTarget: WebGLRenderTarget, x: number, y: number, width: number, height: number, buffer: TypedArray): void;
  copyFramebufferToTexture(texture: Texture, position?: Vector2 | null, level?: number): void;
  initTexture(texture: Texture): void;
  dispose(): void;
  forceContextLoss(): void;
}

// ---- animation

/** The numeric keyframe tracks (Number/Vector/Quaternion/Color; three converts times and values to Float32Array). */
export declare class KeyframeTrack {
  constructor(name: string, times: ArrayLike<number>, values: ArrayLike<number>, interpolation?: number);
  name: string;
  times: Float32Array;
  values: Float32Array;
}
export declare class AnimationClip {
  constructor(name?: string, duration?: number, tracks?: KeyframeTrack[]);
  name: string;
  duration: number;
  tracks: KeyframeTrack[];
}
export declare class AnimationAction {
  loop: number;
  repetitions: number;
  clampWhenFinished: boolean;
  enabled: boolean;
  paused: boolean;
  time: number;
  timeScale: number;
  weight: number;
  zeroSlopeAtEnd: boolean;
  zeroSlopeAtStart: boolean;
  play(): this;
  stop(): this;
  reset(): this;
  isRunning(): boolean;
  setLoop(mode: number, repetitions: number): this;
  setEffectiveWeight(weight: number): this;
  getEffectiveWeight(): number;
  setEffectiveTimeScale(timeScale: number): this;
  getEffectiveTimeScale(): number;
  setDuration(duration: number): this;
  fadeIn(duration: number): this;
  fadeOut(duration: number): this;
  crossFadeTo(fadeInAction: AnimationAction, duration: number, warp?: boolean): this;
  getClip(): AnimationClip;
}
export declare class AnimationMixer extends EventDispatcher {
  constructor(root: Object3D);
  time: number;
  timeScale: number;
  clipAction(clip: AnimationClip, root?: Object3D, blendMode?: number): AnimationAction;
  existingAction(clip: AnimationClip, root?: Object3D): AnimationAction | null;
  stopAllAction(): this;
  update(deltaTime: number): this;
  setTime(time: number): this;
  uncacheRoot(root: Object3D): void;
}

// ---- constants (three's numeric enums and colour-space names)

export declare const REVISION: string;
export declare const FrontSide: number, BackSide: number, DoubleSide: number;
export declare const NoBlending: number, NormalBlending: number, AdditiveBlending: number, SubtractiveBlending: number, MultiplyBlending: number, CustomBlending: number;
export declare const AddEquation: number, SubtractEquation: number, ReverseSubtractEquation: number, MinEquation: number, MaxEquation: number;
export declare const ZeroFactor: number, OneFactor: number, SrcColorFactor: number, OneMinusSrcColorFactor: number, SrcAlphaFactor: number,
  OneMinusSrcAlphaFactor: number, DstAlphaFactor: number, OneMinusDstAlphaFactor: number, DstColorFactor: number, OneMinusDstColorFactor: number;
export declare const NoToneMapping: number, LinearToneMapping: number, ReinhardToneMapping: number, CineonToneMapping: number,
  ACESFilmicToneMapping: number, AgXToneMapping: number, NeutralToneMapping: number;
export declare const BasicShadowMap: number, PCFShadowMap: number, PCFSoftShadowMap: number, VSMShadowMap: number;
export declare const UVMapping: number, EquirectangularReflectionMapping: number, EquirectangularRefractionMapping: number;
export declare const RepeatWrapping: number, ClampToEdgeWrapping: number, MirroredRepeatWrapping: number;
export declare const NearestFilter: number, NearestMipmapNearestFilter: number, NearestMipmapLinearFilter: number,
  LinearFilter: number, LinearMipmapNearestFilter: number, LinearMipmapLinearFilter: number;
export declare const UnsignedByteType: number, ByteType: number, ShortType: number, UnsignedShortType: number, IntType: number,
  UnsignedIntType: number, FloatType: number, HalfFloatType: number, UnsignedInt248Type: number;
export declare const AlphaFormat: number, RGBFormat: number, RGBAFormat: number, DepthFormat: number, DepthStencilFormat: number,
  RedFormat: number, RedIntegerFormat: number, RGFormat: number, RGIntegerFormat: number, RGBAIntegerFormat: number;
export declare const StaticDrawUsage: number, DynamicDrawUsage: number, StreamDrawUsage: number;
export declare const LoopOnce: number, LoopRepeat: number, LoopPingPong: number;
export declare const BasicDepthPacking: number, RGBADepthPacking: number;
export declare const NoColorSpace: '', SRGBColorSpace: 'srgb', LinearSRGBColorSpace: 'srgb-linear';
export declare const GLSL1: '100', GLSL3: '300 es';
