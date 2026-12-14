/* Factory binding kept separate from store.ts's page-lifetime NoteStore.
   Bootstrap can install Rust before importing that browser composition. */
import type {AppStore, SessionState, StoreOptions} from './store.js';
export interface RustStore extends AppStore {readonly backend: 'rust'; dispose(): void}
export interface StoreBackend {initialSession(): SessionState; create(options?: StoreOptions): RustStore}
let backend: StoreBackend | undefined, used = false;
function required(): StoreBackend {
  if (!backend) throw new Error('Rust application store has not been initialized.');
  used = true; return backend;
}
export function installRustStore(next: StoreBackend): void {
  if (used) throw new Error('Rust application store is already in use.');
  backend = next;
}
export const initialSession = (): SessionState => required().initialSession();
export const createStore = (options?: StoreOptions): RustStore => required().create(options);
