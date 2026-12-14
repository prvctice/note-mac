/* Share a take through the system share sheet (Web Share Level 2). Offered only where this
   browser can share a file of the take's type, so no device shows a choice that cannot work.

   An ES module (the exports import it). */
import type {Take} from './note-take.js';

/** The share sheet this browser offers (navigator), as the share code uses it. */
export interface ShareNavigator { share?(data: {files: File[]}): Promise<void>; canShare?(data: {files: File[]}): boolean }
export type ShareOutcome = 'shared' | 'cancelled' | 'again' | 'failed';
export interface ShareOptions {
  control: {disabled: boolean};
  status: {textContent: string | null};
  row?: Element | null;
  name: string;
  /** The take's content, loaded on demand. */
  content(): Promise<{media: Blob}>;
}

// window in the page; the context's global in node tests.
const root = (typeof window === 'object' ? window : globalThis) as typeof globalThis & Window;
var TYPES: Record<string, string> = {'.mp4': 'video/mp4', '.m4a': 'audio/mp4'};
function baseType(type: unknown): string { return String(type || '').split(';')[0].trim().toLowerCase(); }
// The take's media type without codecs; a stored take has no media in memory, so its extension decides.
function typeFor(take: Pick<Take, 'media' | 'containerExt' | 'mode'>): string {
  return baseType(take.media && take.media.type) || TYPES[take.containerExt as string] || (take.mode === 'video' ? 'video/webm' : 'audio/webm');
}
function makeFile(parts: BlobPart[], name: string, type: string): File { return new root.File(parts, name, {type: type}); }
// Share sheets accept by type and count, so an empty file of the take's type answers for the real one.
function canShareTake(nav: ShareNavigator | null | undefined, take: Take, name?: string): boolean {
  try {
    return !!(nav && typeof nav.share === 'function' && typeof nav.canShare === 'function' && typeof root.File === 'function' &&
      nav.canShare({files: [makeFile([], name || 'take' + (take.containerExt || ''), typeFor(take))]}));
  } catch (_) { return false; }
}
// Cancelling the sheet is silent. A sheet refused for want of a fresh tap keeps the file ready for the next one.
function outcome(error: {name?: string} | null | undefined): ShareOutcome {
  if (!error) return 'shared';
  if (error.name === 'AbortError') return 'cancelled';
  if (error.name === 'NotAllowedError') return 'again';
  return 'failed';
}
var MESSAGES: Record<ShareOutcome, string> = {shared: '', cancelled: '', again: 'Ready to share. Choose Share again.', failed: 'Sharing could not start. Download the take instead.'};
async function shareTake(nav: ShareNavigator, take: Take, options: ShareOptions): Promise<ShareOutcome | 'busy'> {
  var control = options.control, status = options.status, row = options.row, file = take.shareFile, result: ShareOutcome;
  if (row && row.getAttribute('aria-busy') === 'true') return 'busy';
  if (row) row.setAttribute('aria-busy', 'true');
  control.disabled = true; take.shareFile = null;
  try {
    if (!file) {
      status.textContent = 'Preparing to share…';
      var content = await options.content();
      file = makeFile([content.media], options.name, typeFor({media: content.media, containerExt: take.containerExt, mode: take.mode}));
    }
    await nav.share!({files: [file]});
    result = 'shared'; status.textContent = MESSAGES.shared;
  } catch (error) {
    // A take that cannot be read says why; the share sheet's own failures stay generic.
    result = file ? outcome(error as {name?: string}) : 'failed';
    if (result === 'again') take.shareFile = file;
    status.textContent = file ? MESSAGES[result] : (error && (error as Error).message) as string || MESSAGES.failed;
  } finally { control.disabled = false; if (row) row.setAttribute('aria-busy', 'false'); }
  return result;
}
const NoteShare = {typeFor: typeFor, canShareTake: canShareTake, outcome: outcome, shareTake: shareTake, messages: MESSAGES};
export type NoteShareApi = typeof NoteShare;

export {typeFor, canShareTake, outcome, shareTake, MESSAGES as messages, NoteShare};

