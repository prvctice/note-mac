/* Shared mixer layout and value policy. The browser supplies property reads;
   the installed Rust backend owns supported strips, ranges and normalization. */
import type {StripValues, MixerValues, ChannelId} from './audio-engine.js';
export interface MixerShape {
  readonly tracks: number;
  readonly strips: readonly string[];
  readonly channels: readonly string[];
  readonly bands: Readonly<Record<'low' | 'mid' | 'high', Readonly<{type: BiquadFilterType; frequency: number; Q?: number}>>>;
  readonly ranges: Readonly<Record<'level' | 'pan' | 'low' | 'mid' | 'high', readonly number[]>>;
  defaults(channel: string): StripValues;
  values(channel: string, patch?: unknown, base?: unknown): StripValues;
  normalize(mixer: unknown): MixerValues;
  gain(db: number): number;
  channelFor(owner?: string | null, armed?: number): ChannelId;
  readonly RAMP: number;
}
export type MixerShapeFactory = (tracks?: number) => MixerShape;
let factory: MixerShapeFactory | undefined, used = false;
export function installRustMixerShape(next: MixerShapeFactory): void {
  if (used) throw new Error('Rust mixer shape is already in use.');
  factory = next;
}
export function createMixerShape(tracks?: number): MixerShape {
  if (!factory) throw new Error('Rust mixer shape has not been initialized.');
  used = true;
  return factory(tracks);
}
