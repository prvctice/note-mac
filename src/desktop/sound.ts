// Sound fields over native snapshots: the frontend-facing SoundFields (src/ui/sound-fields.ts) for the Tracks band's
// sound page. Rust owns every value (the characters, each chain's parameters, their mapping from the axes); this reads
// the published state and sends actions, whose replies describe the addressed chain.
import type {SoundFields} from '../ui/sound-fields.js';
import type {SoundState} from '../platform/protocol.generated.js';
import {snapshot, subscribe, desktopSound, desktopEnsure, fail} from './client.js';

export function createDesktopSoundFields(): SoundFields {
    const listeners = new Set<() => void>();
    let last: SoundState | null = snapshot.soundFields;
    subscribe(s => {
        if (s.soundFields === last) return;
        last = s.soundFields;
        for (const fn of [...listeners]) { try { fn(); } catch (error) { fail(error); } }
    });
    return {
        state: () => snapshot.soundFields,
        act: action => { desktopEnsure(); return desktopSound(action); },
        subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    };
}
