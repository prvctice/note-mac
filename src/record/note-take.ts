/* Stable take-model API. Rust owns schema, defaults, derived names and clock
   precedence; media, PCM, metadata objects and local calendar access stay in the host. */
import type {Pcm} from './note-wav.js';
import type {LogEvent, SessionInfo} from './note-session.js';

export interface Stamp { label: string; file: string }
export interface PcmStats { frames?: number; rate?: number }
export interface TakeFields {
  id: string; createdAt: number; name: string; scene: string; mode: string;
  containerLabel: string; containerExt: string; duration: number; stamp: Stamp;
  bpm: number; session: SessionInfo; midiEvents: LogEvent[]; pcmStats: PcmStats; downloaded: boolean;
}
export interface Take extends Partial<Omit<TakeFields, 'session'>> { session?: SessionInfo | null; media?: Blob | null; pcm?: Pcm | null; shareFile?: File | null }
export type TakeRecord = Partial<TakeFields> & {schema: number; downloaded: boolean};
export type LoadedTake = TakeRecord & {midiEvents: LogEvent[]; stamp: Stamp; containerExt: string; containerLabel: string};
export const SCHEMA = 2;
export const FIELDS: (keyof TakeFields)[] = ['id','createdAt','name','scene','mode','containerLabel','containerExt','duration','stamp','bpm','session','midiEvents','pcmStats','downloaded'];
export interface TakeBackend {
  readonly backend?: 'rust';
  stamp(date?: number | null): Stamp;
  toRecord(take: Take): TakeRecord;
  fromRecord(row: Take | null | undefined): LoadedTake;
  stale(row: object | null | undefined): boolean;
  rate(take: Take): number;
  frames(take: Take): number;
  fileName(take: Take, ext?: string): string;
  title(take: Take): string;
}
let backend: TakeBackend | null = null, used = false;
export function installRustTake(next: TakeBackend): void {
  if (used) throw new Error('Install the Rust take model before the instrument starts.');
  backend = next;
}
function required(): TakeBackend {
  if (!backend) throw new Error('The Rust take model is not initialized.');
  used = true;
  return backend;
}
export const stamp: TakeBackend['stamp'] = (...args) => required().stamp(...args);
export const toRecord: TakeBackend['toRecord'] = (...args) => required().toRecord(...args);
export const fromRecord: TakeBackend['fromRecord'] = (...args) => required().fromRecord(...args);
export const stale: TakeBackend['stale'] = (...args) => required().stale(...args);
export const rate: TakeBackend['rate'] = (...args) => required().rate(...args);
export const frames: TakeBackend['frames'] = (...args) => required().frames(...args);
export const fileName: TakeBackend['fileName'] = (...args) => required().fileName(...args);
export const title: TakeBackend['title'] = (...args) => required().title(...args);
export const NoteTake = {SCHEMA, FIELDS, stamp, toRecord, fromRecord, stale, rate, frames, fileName, title};
export type NoteTakeApi = typeof NoteTake;
