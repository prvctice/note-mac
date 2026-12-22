// The Sound panel's square over native sound fields: across is the armed track's Attitude axis x (Clean ↔ Worn),
// up is its Environment axis x (Close ↔ Far). Rust owns the values (ChainControls behind SoundAction); this picks
// what the square moves and sends the moves. The song keeps the result (the track's sound is in its document).
//
// What it moves, per field, the first time it is dragged:
//   - the track's own choice, when it has one (the pro page's, or an earlier drag's);
//   - else the instrument's own field: a library definition's attitude or environment (the published
//     `instrumentFields`), taken whole (`{kind: 'own'}`: the track plays the definition's section, read from the
//     definition, at its axes), so the square moves the instrument's own sound and never puts another in its place;
//   - else a captured one (its library characters <id>-attitude, <id>-environment);
//   - else, only for an instrument with no such field of its own, the shipped defaults: Worn cassette as the attitude,
//     and the song's room as the environment: the song's own environment when it has one, else Small wood room, the
//     shipped room nearest the plain room.
// Until then the point shows where those would start, and the instrument plays as it was made. reset() (the panel's
// Reset key, a double-click on the square) gives the track's fields back: the instrument plays as it was made.
import type {FieldSound, SoundField} from '../platform/protocol.generated.js';
import type {SoundSquareModel} from '../ui/sound-controls.js';
import {snapshot, subscribe, desktopSound, desktopEnsure, fail} from './client.js';

const DEFAULT_ATTITUDE = 'worn-cassette', PLAIN_ROOM = 'small-wood-room';

export function createDesktopSoundSquare(): SoundSquareModel {
  const listeners = new Set<() => void>();
  const armed = () => snapshot.audio?.loop?.state.armed ?? 0;
  const instrumentOf = (track: number) => snapshot.audio?.loop?.instruments[track] || snapshot.audio?.instrument || '';
  const own = (track: number, field: SoundField): FieldSound | null => snapshot.soundFields?.tracks[track]?.[field] || null;
  const character = (id: string, field: SoundField) => snapshot.soundFields?.characters.find(c => c.id === id && c.field === field) || null;
  // The instrument's own field, for the instrument the track plays now.
  const ownField = (track: number, field: SoundField): [number, number] | null => {
    const f = snapshot.soundFields?.instrumentFields?.[track];
    return f && f.instrument && f.instrument === instrumentOf(track) ? f[field] : null;
  };
  // What a field starts as when the square first moves it: the instrument's own field, or a character, and its axes.
  function start(track: number, field: SoundField): {character: string; axes: [number, number]; own?: true} | null {
    const mine = ownField(track, field);
    if (mine) return {character: instrumentOf(track), axes: mine, own: true};
    const captured = character(instrumentOf(track) + '-' + field, field);
    if (captured) return {character: captured.id, axes: captured.axes};
    if (field === 'environment') {
      const song = snapshot.soundFields?.song;
      if (song && character(song.character, field)) return {character: song.character, axes: song.axes};
    }
    const shipped = character(field === 'attitude' ? DEFAULT_ATTITUDE : PLAIN_ROOM, field);
    return shipped && {character: shipped.id, axes: shipped.axes};
  }
  const axesOf = (track: number, field: SoundField): [number, number] | null => own(track, field)?.axes || start(track, field)?.axes || null;
  // A drag: the field's choice once, then the latest position (the bridge coalesces the moves).
  // Two tracks can be making their first choices at once on a slow bridge.
  const choosing = new Map<number, {instrument: string; latest: [number, number]}>();
  async function send(track: number, [x, y]: [number, number]): Promise<void> {
    for (const [field, value] of [['attitude', x], ['environment', y]] as [SoundField, number][]) {
      const axes = axesOf(track, field);
      if (!axes) continue;
      await desktopSound({kind: 'axes', track, field, x: value, y: axes[1]});
    }
  }
  function move(x: number, y: number): void {
    desktopEnsure();
    const track = armed();
    const latest: [number, number] = [Math.max(0, Math.min(1, x)), Math.max(0, Math.min(1, y))];
    const pending = choosing.get(track), instrument = instrumentOf(track);
    if (pending?.instrument === instrument) { pending.latest = latest; return; }
    const missing = (['attitude', 'environment'] as SoundField[]).filter(f => !own(track, f));
    if (!missing.length) { void send(track, latest).catch(fail); return; }
    const request = {instrument, latest};
    choosing.set(track, request);
    const current = () => choosing.get(track) === request && instrumentOf(track) === instrument;
    void (async () => {
      for (const field of missing) {
        if (!current()) return;
        const from = start(track, field);
        if (!from) continue;
        if (from.own) await desktopSound({kind: 'own', track, field});
        else await desktopSound({kind: 'choose', track, field, character: from.character});
        // The song's room starts where the song has it.
        if (field === 'environment' && !from.own && from.character === snapshot.soundFields?.song?.character)
          await desktopSound({kind: 'axes', track, field, x: from.axes[0], y: from.axes[1]});
      }
      // The published state now names the choices; send where the point is, and again while the drag moved on
      // during that send (a move made meanwhile only updates `latest`), so the square rests where the drag ended.
      const startTime = performance.now();
      while (current() && missing.some(f => !own(track, f) && start(track, f)) && performance.now() - startTime < 2000) await new Promise(r => setTimeout(r, 20));
      for (let sent: [number, number] | null = null; current() && request.latest !== sent;) { sent = request.latest; await send(track, sent); }
    })().catch(fail).finally(() => { if (choosing.get(track) === request) choosing.delete(track); });
  }
  // The track's fields go: the instrument plays as it was made (the Reset key; one chosen anywhere opens so by itself).
  function reset(): void {
    const track = armed();
    choosing.delete(track);
    if (!own(track, 'attitude') && !own(track, 'environment')) return;
    void (async () => {
      for (const field of ['attitude', 'environment'] as SoundField[])
        if (own(track, field)) await desktopSound({kind: 'choose', track, field, character: null});
    })().catch(fail);
  }
  let key = '';
  subscribe(() => {
    const t = armed(), next = JSON.stringify([t, instrumentOf(t), snapshot.soundFields?.revision, snapshot.soundFields?.tracks[t], snapshot.soundFields?.instrumentFields?.[t]]);
    if (next === key) return;
    key = next;
    for (const fn of [...listeners]) { try { fn(); } catch (error) { fail(error); } }
  });
  return {
    position() {
      if (!snapshot.soundFields) return null;
      const t = armed(), a = axesOf(t, 'attitude'), e = axesOf(t, 'environment');
      return a && e ? [a[0], e[0]] : null;
    },
    move,
    // A room of its own: the track's, or the instrument's (a definition with an environment skips the song's room).
    ownRoom: () => !!own(armed(), 'environment') || !!ownField(armed(), 'environment'),
    moved: () => !!own(armed(), 'attitude') || !!own(armed(), 'environment'),
    reset,
    onChange(fn) { listeners.add(fn); },
  };
}
