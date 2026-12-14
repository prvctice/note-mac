/* Whether a video has a picture its texture does not hold yet, so a scene copies it (texImage2D) only then.

   Copying a video into a texture costs a full upload, and in WebKit it can block until the decoder hands over a new
   frame (Shimmer's note, scenes/shimmer/app-scene.ts hasNewFrame). A 24 fps clip drawn at 60 fps was copied 2.5 times
   per new frame; a paused or seeking one every frame. The texture already holds the frame it was last given, so skipping
   a copy of the same frame leaves exactly the same texture.

   The rule (fresh()):
   - nothing to copy yet (readyState < 2): no (callers keep their own fallbacks);
   - a video this gate has not copied before (a new shot, a file loaded): yes, whatever its state (the texture holds
     another video's picture);
   - seeking: no (the picture is the old one until the seek lands; the copy follows when it has);
   - playing where the browser announces presented frames (requestVideoFrameCallback, WebKit and Chromium): yes only
     when a frame was presented since the last copy;
   - otherwise (paused, or no frame callbacks): yes only when its currentTime moved since the last copy (a paused video's
     picture is the one at its currentTime).
   copied() records what the texture now holds. One gate per texture. */
type FrameCallbackVideo = HTMLVideoElement & {requestVideoFrameCallback?: (cb: () => void) => number};
export interface VideoFrameGate {
  /** True when `video` has a picture the texture does not hold. */
  fresh(video: HTMLVideoElement): boolean;
  /** The texture was just given `video`'s current picture. */
  copied(video: HTMLVideoElement): void;
  /** Copies so far (tests, stats). */
  readonly copies: number;
}
export function createVideoFrameGate(): VideoFrameGate {
  // The video whose frames are counted, its presented-frame count (-1: the browser does not announce frames), and what
  // the texture holds: which video, at which time, after how many presented frames.
  let tracked: HTMLVideoElement | null = null, frames = -1;
  let held: HTMLVideoElement | null = null, heldTime = NaN, heldFrames = -1, copies = 0;
  function track(video: HTMLVideoElement): void {
    if (tracked === video) return;
    tracked = video; frames = -1;
    const rvfc = (video as FrameCallbackVideo).requestVideoFrameCallback;
    if (!rvfc) return;
    frames = 0;
    // Counts until another video is tracked (a dropped video's chain ends at its next frame, or never: it has no src).
    const tick = (): void => { if (tracked !== video) return; frames++; rvfc.call(video, tick); };
    rvfc.call(video, tick);
  }
  return {
    fresh(video) {
      track(video);
      if (video.readyState < 2) return false;
      if (held !== video) return true;
      if (video.seeking) return false;
      if (!video.paused && frames >= 0) return frames !== heldFrames;
      return video.currentTime !== heldTime;
    },
    copied(video) { track(video); held = video; heldTime = video.currentTime; heldFrames = frames; copies++; },
    get copies() { return copies; },
  };
}
