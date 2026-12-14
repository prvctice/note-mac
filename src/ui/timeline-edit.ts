/* Tracks edit model. Rust plans gestures and orders looper commands; the host
   retains the existing live selections, callbacks and single-undo batches. */
import type {TimelineEdit} from './note-timeline.js';
import {SHOWN_TRACKS} from '../core/tracks.js';
/** The lanes the band shows now: the song's tracks (src/core/tracks.ts tracksShown). One band per page owns it
    (note-timeline.ts sets it as its song's count changes); the edit model maps a track outside it to the first lane. */
let lanesNow = SHOWN_TRACKS;
export const lanes = (): number => lanesNow;
export function setLanes(count: number): void {
  if (!Number.isInteger(count) || count < 1) throw new Error('The band shows at least one lane.');
  lanesNow = count;
}
export const EPS = 1e-3;
/** Capability inspection is a host operation; optional looper methods are live. */
export const fn = <T extends object, K extends keyof T>(o: T | null | undefined, k: K): o is T & Required<Pick<T, K>> => !!o && typeof o[k] === 'function';
export interface TimelineEditBackend {
  readonly backend: 'rust';
  readonly edit: TimelineEdit;
  bind(edit: TimelineEdit): void;
  lane(track: unknown): number;
  clamp(value: number, low: number, high: number): number;
}
let backend: TimelineEditBackend | undefined, used = false;
export function installRustTimelineEdit(next: TimelineEditBackend): void {
  if (used) throw new Error('The Rust timeline edit model is already in use.');
  next.bind(Edit); backend = next;
}
function required(): TimelineEditBackend {
  if (!backend) throw new Error('The Rust timeline edit model has not been initialized.');
  used = true; return backend;
}
export const lane = (track: unknown): number => required().lane(track);
export const clamp = (value: number, low: number, high: number): number => required().clamp(value, low, high);
export function timelineEditBackend(): 'rust' { return required().backend; }
export const Edit: TimelineEdit = {
  grid: (...args) => required().edit.grid(...args),
  clampMove: (...args) => required().edit.clampMove(...args),
  dragMove: (...args) => required().edit.dragMove(...args),
  dragResize: (...args) => required().edit.dragResize(...args),
  dragRegion: (...args) => required().edit.dragRegion(...args),
  loopTimes: (...args) => required().edit.loopTimes(...args),
  cycleBars: (...args) => required().edit.cycleBars(...args),
  move: (...args) => required().edit.move(...args),
  resize: (...args) => required().edit.resize(...args),
  remove: (...args) => required().edit.remove(...args),
  add: (...args) => required().edit.add(...args),
  place: (...args) => required().edit.place(...args),
  clip: (...args) => required().edit.clip(...args),
  nudge: (...args) => required().edit.nudge(...args),
  clearTrack: (...args) => required().edit.clearTrack(...args),
  regionMove: (...args) => required().edit.regionMove(...args),
  regionDelete: (...args) => required().edit.regionDelete(...args),
  regionDuplicate: (...args) => required().edit.regionDuplicate(...args),
  regionSplit: (...args) => required().edit.regionSplit(...args),
  regionLoop: (...args) => required().edit.regionLoop(...args),
  gridStep: (...args) => required().edit.gridStep(...args),
  snapBeat: (...args) => required().edit.snapBeat(...args),
};
