/* The takes shelf's actions (the website's Recordings, src/ui/panels/recordings-panel.ts, draws them as kit rows): per
   take its title, length and save status; Play (sound in place, one at a time; film in the player overlay); its
   downloads from the export registry (note-export.js, in its order, through one download path); Rename; Delete (a take
   never downloaded is confirmed first, in the browser's own dialog); after a failed save, Retry. Also the shelf's audio
   player and the film player's stop, the one download path (an anchor click) and opening the recordings after a take.
   No rows of its own: render() tells whoever draws them (onChange) and the page (rendered). The film player overlay
   (#player-overlay) opens and closes here; its layer is release-ui.ts's (playerChanged), its output device-setup.ts's
   (output). The shelf's state is src/record/takes.ts. Import-only (main.ts creates it; the interface's parts reach it
   through connectInterface()). */
import type {Emit, Timers} from '../core/host.js';
import {defaultTimers} from '../core/host.js';
import type {NoteTakeApi} from '../record/note-take.js';
import type {NoteExportApi} from '../record/note-export.js';
import type {ShareNavigator} from '../record/note-share.js';
import type {Take, TakeShelf} from '../record/takes.js';

export interface TakesViewHost {
  document: Pick<Document, 'getElementById' | 'createElement' | 'body'>;
  window: {confirm(text: string): boolean};
  /** The take player's output (device-setup.js), once it is wired. */
  output?(): {route(media: HTMLMediaElement): unknown} | undefined;
  /** The recordings, opened (the website's Recordings panel), once it is wired. */
  menus?(): {showRecordings(): void} | undefined;
  /** The take player is a layer (src/ui/layer.ts): it opened or closed. */
  playerChanged?(): void;
  /** After every render (the Recordings panel's search and selection follow). */
  rendered?(): void;
  shelf: () => TakeShelf;
  Take: Pick<NoteTakeApi, 'title' | 'fileName'>;
  Export: Pick<NoteExportApi, 'available'>;
  library(): {deleteTake(id: string): Promise<unknown>; renameTake(id: string, name: string): Promise<unknown>; thumbnail(scene: string): string; sceneName(scene: string): string} | undefined;
  navigator: ShareNavigator;
  release(): string;
  /** The recording status line. */
  status(text: string): void;
  emit: Emit;
  URL: {createObjectURL(blob: Blob): string; revokeObjectURL(url: string): void};
  Audio: new (src: string) => HTMLAudioElement;
  timers?: Timers;
}
/** One of a take's downloads (or Share), in the registry's order. */
export interface TakeDownload { readonly id: string; readonly label: string; run(): Promise<void> }
export interface TakesView {
  /** The rows changed: whoever draws them draws again. */
  render(): void;
  /** Follow the rows; returns the way to stop. */
  onChange(fn: () => void): () => void;
  /** The takes, newest first. */
  takes(): readonly Take[];
  /** A take's name as shown. */
  title(take: Take): string;
  /** Its sound plays in place now (Play is lit). */
  playing(take: Take): boolean;
  /** Play (or stop) a sound take in place; a film opens in the player overlay. */
  play(take: Take): Promise<void>;
  /** Its downloads, from the export registry in its order (the take's own file first). */
  downloads(take: Take): TakeDownload[];
  /** Rename it (stored too, when it is saved); false when it could not be. */
  rename(take: Take, name: string): Promise<boolean>;
  /** Delete it (confirmed first when it was never downloaded); false when declined or it failed. */
  remove(take: Take): Promise<boolean>;
  /** Save it again after a failed save. */
  retry(take: Take): void;
  /** Where it is kept: 'Saving to this browser…', 'Saved in this browser' or 'Not saved · Download before leaving'. */
  storage(take: Take): string;
  /** The last word on it (a download started, a name saved, a failure); '' when none. */
  note(take: Take): string;
  /** Stops the shelf's own audio player. */
  stopAudio(): void;
  /** Stops whatever is playing from these takes, the film player included. */
  stopPlayback(ids: Set<string>): void;
  /** Starts a download of `blob` as `name` (the one path every export takes). */
  download(blob: Blob, name: string): void;
  /** After a take: the recordings open. */
  show(): void;
  /** Closes the film player (its Close). */
  closePlayer(): void;
}

export function fmtDur(s: number): string {
  return Math.floor(s / 60) + ':' + String(Math.floor(s % 60)).padStart(2, '0');
}

export function createTakesView(host: TakesViewHost): TakesView {
  const doc = host.document, timers = host.timers || defaultTimers;
  const byId = <T extends HTMLElement = HTMLElement>(id: string): T => doc.getElementById(id) as T;
  let playingAudio: HTMLAudioElement | null = null, playingId: string | null = null;
  const listeners = new Set<() => void>(), notes = new Map<string, string>(), busy = new Set<string>();
  const render = () => { host.shelf().syncWarning(); for (const fn of [...listeners]) fn(); host.rendered?.(); };
  const say = (take: Take, text: string) => { notes.set(take.id, text); render(); };

  function download(blob: Blob, name: string): void {
    const a = doc.createElement('a');
    a.href = host.URL.createObjectURL(blob);
    a.download = name;
    doc.body.appendChild(a);
    a.click();
    timers.setTimeout(() => { host.URL.revokeObjectURL(a.href); a.remove(); }, 4000);
  }
  function stopAudio(): void {
    const was = playingId;
    if (playingAudio) { playingAudio.pause(); host.URL.revokeObjectURL(playingAudio.src); playingAudio.removeAttribute('src'); playingAudio.load(); playingAudio = null; }
    playingId = null;
    if (was) render();
  }
  function stopPlayback(ids: Set<string>): void {
    const vid = doc.getElementById('player-video');
    if (playingId && ids.has(playingId)) stopAudio();
    if (vid && ids.has(vid.dataset.takeId!)) byId('player-close').click();
  }
  // The film player: Close stops it and lets the film go.
  function closePlayer(): void {
    const vid = byId<HTMLVideoElement>('player-video');
    vid.pause();
    if (vid.src) { host.URL.revokeObjectURL(vid.src); vid.removeAttribute('src'); vid.load(); }
    delete vid.dataset.takeId;
    byId('player-overlay').classList.remove('open');
    host.playerChanged?.();
  }
  byId('player-close').addEventListener('click', closePlayer);

  async function play(take: Take): Promise<void> {
    if (busy.has('play:' + take.id)) return;
    busy.add('play:' + take.id);
    try {
      const shelf = host.shelf(), content = await shelf.content(take);
      if (take.deleting) return;
      if (take.mode === 'video') {
        const overlay = byId('player-overlay'), vid = byId<HTMLVideoElement>('player-video');
        host.output?.()?.route(vid);
        stopAudio();
        if (vid.src) host.URL.revokeObjectURL(vid.src);
        vid.src = host.URL.createObjectURL(content.media); vid.dataset.takeId = take.id;
        overlay.classList.add('open');
        host.playerChanged?.();
        vid.play().catch(() => { host.status('Use the video Play control to start playback.'); });
      } else if (playingId === take.id) stopAudio();
      else {
        stopAudio();
        const audio = playingAudio = new host.Audio(host.URL.createObjectURL(content.media));
        host.output?.()?.route(audio);
        audio.onended = () => { if (playingAudio === audio) stopAudio(); };
        playingId = take.id; render();
        audio.play().catch(() => { if (playingAudio === audio) stopAudio(); host.status('Playback could not start. Try Play again or download the take.'); });
      }
    } catch (error) { host.status((error as Error).message || 'Could not load this take.'); }
    finally { busy.delete('play:' + take.id); }
  }

  // Exports come from the registry (note-export.js) in its order: one download path for all; one at a time per take.
  function downloads(take: Take): TakeDownload[] {
    const shelf = host.shelf();
    return host.Export.available(take, {navigator: host.navigator}).map(exporter => ({id: exporter.id, label: String(exporter.label(take)), async run() {
      if (busy.has(take.id)) return;
      // Share speaks through its own status and control (note-share.ts): they write here.
      const status = {get textContent() { return notes.get(take.id) || ''; }, set textContent(text: string) { say(take, text); }};
      const control = {disabled: false};
      const ctx = {content: () => shelf.content(take), release: host.release(), navigator: host.navigator, control, status};
      if (exporter.kind === 'share') { await exporter.run(take, ctx); return; }
      busy.add(take.id); say(take, 'Preparing ' + exporter.noun(take) + '…');
      try {
        // Give the progress message a painted frame before encoding a long take.
        await new Promise(resolve => { timers.setTimeout(() => resolve(undefined), 32); });
        const blob = await exporter.run(take, ctx) as Blob;
        if (take.deleting) return;
        download(blob, host.Take.fileName(take, exporter.ext(take)));
        if (exporter.backup(take)) shelf.markDownloaded(take);
        busy.delete(take.id); say(take, exporter.noun(take) + ' download started.');
      } catch (error) { busy.delete(take.id); say(take, (error as Error).message || 'Download could not start. Try again.'); }
    }}));
  }

  async function rename(take: Take, name: string): Promise<boolean> {
    const next = name.trim().slice(0, 80);
    if (!next || next === host.Take.title(take)) return false;
    try {
      if (take.persistent) await host.library()!.renameTake(take.id, next);
      take.name = next; say(take, 'Name saved.');
      return true;
    } catch (_) { host.status('Name could not be saved. Try again.'); return false; }
  }

  async function remove(take: Take): Promise<boolean> {
    if (take.saving || take.deleting) return false;
    if (!take.downloaded && !host.window.confirm('Delete this take? It has not been downloaded and cannot be recovered.')) return false;
    take.deleting = true;
    stopPlayback(new Set([take.id]));
    try { if (take.persistent) await host.library()!.deleteTake(take.id); }
    catch (_) { take.deleting = false; host.status('Could not delete this take. Try again.'); render(); return false; }
    stopPlayback(new Set([take.id]));
    const takes = host.shelf().takes, at = takes.indexOf(take); if (at !== -1) takes.splice(at, 1);
    notes.delete(take.id);
    host.emit('note-library-change', null);
    render();
    return true;
  }

  return {
    render, stopAudio, stopPlayback, download, closePlayer, play, downloads, rename, remove,
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    takes: () => host.shelf().takes,
    title: take => host.Take.title(take),
    playing: take => playingId === take.id,
    retry(take) { void host.shelf().persist(take); },
    storage: take => take.saving ? 'Saving to this browser…' : take.persistent ? 'Saved in this browser' : 'Not saved · Download before leaving',
    note: take => notes.get(take.id) || '',
    show() { host.menus?.()?.showRecordings(); },
  };
}
