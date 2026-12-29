# NOTE interface system

Treat NOTE as one instrument with consistent controls across surfaces.

- Shared foundations live in [`instrument-menus.css`](../styles/instrument-menus.css): neutral surface, field and border tokens; muted labels; pale blue selection; 8px control corners and 16px menu corners.
- Shared SVG icons and dismiss buttons live in [`design-system.ts`](../src/ui/design-system.ts). Use the same 24px viewBox, 1.7px rounded stroke and 36px circular close target. Icon-only controls need accessible names and visible keyboard focus.
- Close returns to playing. Settings apply immediately.
- Panels share the same materials, control states and spacing rhythm. The [design system](../DESIGN_SYSTEM.md) holds the details.
- Reserve strong color for state, not arbitrary categories. Keep action labels concrete, help secondary, and related controls adjacent.
- Validate both scroll endpoints, keyboard dismissal, and narrow layouts when changing menu chrome.

## One track's notes close up (the piano roll)

"Edit notes" (a MIDI track's or part's menu; Return on a selected part with the band focused) shows that track alone in
the Tracks band, in place of the lanes: a row for every pitch, the playing keyboard's materials turned on their side, and
velocity stems underneath. The "Tracks" key, or Esc with nothing selected, goes back to the lanes as they were. It is the
lanes' own canvas (`src/ui/note-timeline.ts`; geometry and the keyboard in `src/ui/note-roll.ts`), so notes select, drag,
snap and undo the same way in both.

## Quantize and the snap grid

A track's Quantize menu holds Off, 1/4, 1/8, 1/16, their triplets, and Strength… (0 to 100%: how far a note moves
toward the grid; 100, the default, is all the way). The played timing is kept, so both are reversible, and they apply
to recording, playback, export and the lanes alike. Dragging snaps to the zoom's grid, or to a triplet grid chosen from
a right-click on the Snap key or the song Menu's "Snap grid…" (one preference for every song). A song with a triplet
grid or a strength below 100% is stored as version 10.

## An audio part's volume and fades

Each audio part has its own volume (−60 to +12 dB) and a fade in and out on a quarter-sine curve. The part under the
pointer, and the selected one, show a fade handle under each top corner: drag it along the part. The part's Menu has
"Part volume…", "Fade in…" and "Fade out…" for the same three by keys or typing; their sheet stands over the part. The
waveform is drawn at the level and shape it sounds, a fade as its curve, and a level other than 0 dB is printed in the
part's strip. Each drag, step or typed value is one undo step. A split keeps both halves sounding as the whole did; a
trim carries a fade with the edge it is on; a looped part fades in once and out at the end of its last repeat. Where
parts overlap, the newer one covers the older with the same short fade at each cut edge (no crossfade). DAWproject files
carry the fades, not the volume. A song that uses any of them is stored as version 10.

## Section moves

The bar on the ruler is the section: the cycle range, or the whole song while none is set. A right-click on the ruler,
and Edit → Section in the menu bar, offer "Duplicate section" (the range again, right after itself), "Move section to
bar…" (steps or a typed bar number; what it passes closes over), "Insert empty bars" (as many as the range, where it
starts) and "Delete section" (what follows closes the gap). Every track goes together: parts that cross an edge are
split, a looped part that a cut would tear becomes its repeats, and audio, notes, the drums' chain, automation
and recorded movement move with their bars. Drums in Pattern mode have no bars of their own and play on as before. A
take group whose playing take has nothing in a cut stretch drops its other takes there too. Each is one undo step, and
refused while recording.

## Time signature

The song has one time signature: 2/4, 3/4, 4/4 (the default), 5/4, 6/4, 7/4, 6/8, 7/8, 9/8 or 12/8, chosen on the key
under Tap and Click in the Play panel. A beat in NOTE stays a quarter note and the tempo stays quarter notes a minute, so
changing the signature moves nothing: only the bar lines are drawn again. It sets the bar lines and numbers, whole-bar
recording, the count-in, the click and its accents (6/8, 9/8 and 12/8 also accent each dotted beat), the grid and snap,
Link's quantum, the chord bass, the Display, the Library's song pictures, and MIDI import and export.

A bar of drums holds sixteenth steps to match (7/8: 14; a bar of more than sixteen takes two pages). A pattern written in
one signature keeps everything when the signature changes, and it all comes back on the way back. In Song mode the chain
is still one pattern a bar, so its changes move with the bar lines. There are no per-bar signature changes. A new
signature cannot be chosen while recording, and on a song with nothing in it yet it is not saved. The web player has no
control for it and plays a song in 4/4 as before. A song in another signature is stored as version 10.

