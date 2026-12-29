# NOTE design system

NOTE is an instrument you play into a moving picture. The scene is the instrument's
face; everything else is the casing around it. The panels share the Faceplate design.

For standalone controls, see [NOTE UI](packages/ui/README.md). For palettes and contrast checks, see [NOTE Color](packages/color/README.md).

## Stance

The panels are the instrument's faceplate: printed labels, keys you press, lamps that
light and windows that show numbers. It is the rail's language carried into every panel.
Type is set plainly in sentence case, and the casing is one solid dark color.

It is against:

- text links, floating words, a dot as the only sign of state, and cards over the scene;
- sentences of instructions on a panel (a hint goes on the panel's display);
- gloss, glow, bevels, gradients and shadows: state shows as a flat color swap;
- knobs or sliders for scene visuals, and any fine-tuning drawer;
- translucent or blurred panels;
- decorative icons (the glyphs are the NOTE mark, ☆/★ and the kit's few dot-matrix icons).

A scene is chosen, then a look. A few scenes also have a subject. Nothing else about
the picture can be adjusted.

## Zones

| Zone | What it is | Where |
| --- | --- | --- |
| Scene glass | The live canvas, the size of the frame's rounded opening (`--note-radius-frame`, 14px): every scene renders into the opening itself (its canvas sized from it, at its own pixel ratio), and a touch is a fraction of it. Sound never resizes it; the Tracks band and Hide keys change its height, and the side panel its left edge (`--scene-l`). | `#light-canvas`, `instrument-frame.css` |
| Side panel | `#side-panel`, the split view (`src/ui/side-panel.ts`): one panel docked left of the scene, from the top of the frame to the rail, in the solid casing with the frame's corner; the scene keeps the rest, never covered. Docked it has Pop out and Close, and a divider in the gutter (drag, or arrows on it; 320 px panel and 280 px scene at least); popped out it is its own window (`panel.html`) with Put back. A mode, not a layer: opening Sound or a menu leaves it open and Esc never closes it. Its panels are listed under Panels; the Drums cap on the rail and ⌘B open the drums. On a phone it takes the whole frame, the one exception to "never covered". | `side-panel.ts`, `panel-registry.ts`, `panel-doors.ts`, `side-panel.css`, `panels.css`, `src-tauri/src/panels.rs` |
| Picture | The scene carries no type of its own: no scene name, no Note/BPM. Only `#scene-status` sits at its top left (`#scene-readout`), and a scene's could-not-load notice (`#scene-howto`) at its foot. | `scene-shell.js` |
| Rail | `#instrument-rail`, above the keys: the Display from the frame's left edge, then the Mixer, Tracks, Drums (desktop), Library and Hide/Show keys as icons on the Display's caps (`display.icon`). The Display's parts are the ways into About, the Visual panel, Sound and Play and the metronome's switch, so those have no words of their own, and its caps are the loop's record, play and loop. ≤960px: the Display takes its own row, the frame's width, over one row of caps; at ≤700px that row runs 5px past the frame each side so the outer faces line up with the Display's edges and seven 44px targets fit at 320. | `design-system.js`, `panel-doors.ts`, `scene-shell.js`, `transport-ui.js`, `instrument-frame.css`, `transport-ui.css` |
| Tracks band | `#tracks-band`, between the rail and the keys while Tracks is on: one header per active track, up to six, plus a drum lane. It takes `--tracks-h` from the scene's opening. | `transport-ui.*`, `note-timeline.*`, `note-looper.js` |
| Keyboard band | The bottom band (`--kb-h`) holds the physical keyboard (`#console`), with the loop's progress bar along its top edge. | `keyboard.css`, `scene-shell.*`, `transport-ui.*` |
| Panels | One shell (`src/ui/side-panel.ts`), docked in the side panel and registered in `panel-registry.ts`: Play, Sound, Mixer and Drums (desktop), Library (the desktop's songs), Settings and Help (desktop), Chords and Visual, and on the hostless browser page (no native or web host) Recordings and Audio & MIDI. In this document "desktop" also covers the web player, which runs the desktop interface as far as its capabilities allow, and "website" means the hostless page. Beside them are the record menu (`#record-menu`, opened by the Display's ●) and About (`#about-dialog`), which open above the rail as layers. One panel is open at a time, and the keys stay playable under every panel. | `src/ui/panels/*`, `drums-panel.ts`, `kit.ts`, `release-ui.js` |

Safe areas: the casing absorbs notches, the status bar and the home indicator. Position anything that
touches the frame's top or sides with `--frame-t`, `--frame-l` and `--frame-r` (the `--frame-edge`
plus `env(safe-area-inset-*)`). On desktop `--frame-edge` is 8px, the room between the blocks and under the last
one, so the border is even all round and the bottom corners follow the window's; the website keeps 14px. The bottom band uses
`--key-space`/`--visual-bottom`, which already include the bottom inset. All of these, with `--kb-h`,
`--rail-h`, `--tracks-h`, `--display-h`, are defined once in `instrument-tokens.css`.

The bottom of the screen is one stack, bottom to top: the keys (`--key-space`: `--kb-h`, or only the safe area with the keys hidden), the Tracks band
(`--tracks-space`: `--tracks-h` while `body.tracks-open`, else 0) and the rail (`--rail-h`: 64px; 112px
at 701–960px; 100px ≤700px, 148px there while two lines of words wrap, `body.rail-wrapped`). `--visual-bottom` is their sum, where the scene's opening ends. Hide keys
and Tracks each change one term, and everything bound to the stack (the canvases' clip, the rim,
the rail, the band, panels) moves together over `--note-dur-frame`. Never position against the keys
alone when the rail or band sits between.

A scene and its look are chosen in the Visual panel, and the catalog (`scene-catalog.js`) is the one source of every
scene setting's range and options.

## Material and tokens

All values live in `instrument-tokens.css`, color, type, space, motion and layout alike. Read that
file, not copies of it, and never add a fallback (`var(--note-text, #fff)`): every token is always
defined, so a fallback can only go stale. There are no alias names.

- **Case:** black, or white, yellow, orange, red, pink, blue or green, worn dark (the default) or light. Both are chosen in
  Settings → Look (the desktop app only). The values below are the black case's.
  - `<html data-case data-shade>` names a colored one. Its materials are the `[data-case=…]` blocks of
    `instrument-tokens.css` (`src/core/case.ts` sets it before the first paint). Its inks are `src/ui/cases.ts`.
    `src/ui/look.ts` keeps the choice. Black has no light shade.
  - There are three kinds of surface.

    | Surface | Dark | Light |
    | --- | --- | --- |
    | The case: the title strip, the rail's right keys, the keyboard | the color | the color |
    | The Tracks band | black, one rounded container | the color |
    | Panels: the side panels, everything that pops up, every panel's own window | black | the color's pale paper (`--paper-…`) |
    | Screens: dot-matrix windows and menus, type over the scene | black | black |

  - The `:is(…)` lists at the top of `instrument-tokens.css` give a black surface the black case's materials and inks. A
    new panel or screen joins its list. The panels' list is written three times: there twice, and in `kit.css`
    (`.kit-inked`).
  - A panel in a window of its own (`panel.html`, `data-page=panel`) has no `data-case` in dark. Its Mac title bar takes
    the panels' color too (`src-tauri/src/panels.rs` `Paint`, sent by `src/desktop/panels.ts`).
  - A color that is not a token is written `var(--case-…, <the black case's value>)`: the `--case-…` names are unset in
    black and on every black surface.
  - Changing the case turns everything in one frame (`<html data-recolor>` stops transitions for it).
- **Casing:** `--note-casing` `#0d0d0c`. Panels and popovers are that solid color, the
  same as the frame. There is no translucency, backdrop filter or scene tint. The only edge is a
  hairline, `--note-edge` (8% white). There are no drop shadows.
- **Keys and windows:** `--note-key` `#1c1c1b` is every key face (the rail caps' face), with
  `--note-key-hover`, `--note-key-press` (plus a 1px drop) and `--note-key-off` (disabled).
  `--note-window` `#141414` is anything that shows a value (the Display's screen color).
  `--note-lamp` `#3b3a37` is an unlit lamp and every track (a knob's ring, a fader's slot).
- **Corners:** two sizes. `--note-radius-frame` (14px; `--note-radius-panel` is the same) is every big block: the scene,
  panels, the Tracks band, the Display, menus, pop-ups and notices. `--note-radius-key` (6px) is everything inside one:
  keys, windows, a panel's screens, track headers, clips. 14 is a key's 6 and the 8px around it in the Display. Keys that
  join keep 2px where they meet, the focus ring uses 2px, a ring round something follows that thing, lights and knobs
  are round, and the piano's keys keep their rounded ends. A one-line message (`.note-toast`) is as slim as a key and takes the key's corner. No other corner.
- **Text:** `--note-text` `#f2efe8`; `--note-text-muted` `#bdbab3` (labels, secondary);
  `--note-text-faint` `#a19e98` (unselected options, ≥4.5:1); `--note-text-disabled` `#5e5c58`;
  `--note-danger` `#ff6b5e` (destructive words, recording).
- **Color:** no ink is written into the kit. Every ink comes from the page's live deal
  (`NoteDeal.current`, `src/ui/note-deal.ts`) by role: selections and the primary key take the `on`
  ink, Play's figures the `tempo` ink, a mixer strip its track's pair, Drums its pattern ink, Master and
  machine readings white. Labels stay muted paper, never colored. Lit is solid: a block of the ink with its
  pair ink for the letters. `--scene-accent` is set per scene from the catalog `accent`, at runtime by
  `scene-shell.js`; with `--note-dot` (6px) and `--note-glow` it is only the scene's point of light, and never reaches a panel.
- **An ink where it stands:** in a colored case an ink differs from surface to surface. CSS takes `--deal-<role>` and
  `--kit-ink`, which already follow the surface they are used on. Code that paints asks the deal,
  `NoteDeal.current.on[surface]`, with `case`, `band` (Tracks), `panel` or `screen`: `ink(hex)` (3:1 on the color, 4.5:1 on
  black), or `block(hex, pair)` for a solid block, its letters, and the same ink for words (4.5:1). In black each returns the
  ink it was given. `band` and `panel` on the deal itself are the surface's colors, or null where it is black.
- **When the colors change:** `NoteDeal.subscribe(fn)` is the one notice, in every window. The kit re-inks and repaints
  what it dealt, then sends each dealt root the `COLORS` event. Read `NoteDeal.current` when painting and never keep it;
  subscribe only for a color set outside a paint.
- **Rules:** `--note-rule` (12% paper) for hairlines between sections; `--note-track` for sliders.
- **Messages** (`src/ui/notify.ts`): one line at the top center of the scene, in three levels. News is the plain line. A
  problem has a lamp in the `on` ink and at most one key; one that goes on moves to the title strip after 6 s
  (`src/ui/message-strip.ts`). Work at risk is a solid `--note-danger` bar with its type in `--note-casing`, only for real
  loss, and stays until it is fixed. The Messages key is in the strip only while something is unread.
- **Space:** `--note-pad` 24px (20px ≤600px wide), `--note-label-gap` 4px, `--note-row-gap` 12px,
  `--note-target` 44px.

## Type

The only family is Helvetica Neue, in weights 300, 400 and 500. Figures are tabular
(`--note-numeric`). Everything is sentence case, with normal tracking. Nothing uses
`text-transform: uppercase`.

| Size | Token | Use |
| --- | --- | --- |
| 12 | `--note-text-xs` | Labels (muted, 400), the look line under the scene name, the "BPM" unit |
| 14 | `--note-text-sm` | Controls and running text in panels, rail words, the scene name in the readout (500) |
| 18 | `--note-text-md` | Panel titles (500) and item titles |
| 28 | `--note-text-lg` | Dialog titles (300): Record, About |
| 44 | `--note-text-xl` | Big type, one hero reading per page (300): Play's tempo |

A label sits 4–8px from what it labels. Labels never wrap; if one would, shorten it.

## Selection and motion

- **Panels: selection is a lit key.** A chosen key (a selector's option, a latch that is on, the page selector)
  is a solid block of its ink with the ink's pair for the letters; the lit plate glides to a new choice
  (`--note-dur-glide` 280ms, `--note-ease`). A chosen list row keeps the key face and takes the ink on its lamp
  and name. Keys drop 1px and darken in 80ms when pressed; lamps switch without fading. Keyboard focus is a 2px
  on-ink outline, offset 2px. Destructive keys are `--note-danger` text on a normal key.
- **Open state:** the rail icons (Mixer, Tracks, Library, keys) carry no dot:
  their cap prints lit (the deal's on ink on a face of it; the click in the metronome's ink) while the band or
  panel is open, or while the keys show or the click is on, and quiet otherwise. A part of the Display shows its
  panel open differently: it prints at full strength (below).
- **Motion:** dialogs and menus fade and rise 8px over `--note-dur` (240ms); a panel's contents fade as the
  side panel swaps them. The keyboard band
  and rail move together over `--note-dur-frame` (400ms). Under
  `prefers-reduced-motion`, every duration token is 0.
- **Keyboard:** physical keys. A pressed key is lit a cool white from beneath. Its brightness
  follows velocity through `--pressed-level` (0–1, set per key by `main.js`), never the note's color.

## Components

- **Rail word** (`#instrument-rail > button`): 14px, at least 44×44, with the dot when open or on. A door the
  Display cannot hold comes back as one. A rail door opens its panel in the side panel (`panel-doors.ts`: a press
  toggles it, and the button's `aria-expanded` and lit cap follow).
- **Rail icon** (`display.icon`, `.has-icon`): the Mixer (three faders), Tracks (lanes holding parts), Library (takes on a shelf) and the
  keys (a little keyboard) drawn as the Display's caps (#1c1c1b, radius 6, no bevel, the same dot glyph pipeline
  and pitch as ● ▶ ↻), 44px targets abutting at the caps' 44px pitch. The button keeps its id, owner, ARIA and
  title; its words move into a visually hidden label (`.note-icon-label`).
- **Display** (`#rail-display`, the left of the rail; face: `note-display.js`): an exempt physical part, a
  flat dot-matrix screen, `--display-h` tall, from the frame's left edge, no wider than its natural width
  (`display.natural()`: everything shown, parts 9 dots apart; transport-ui.js sets it as max-width), so it hugs
  its parts and narrows with the rail. It shows information, and each part of it opens the place where that information changes
  . Left to right, with a faint dot column between parts:
  - **Color deal** (`note-deal.js`, `window.NoteDeal`, shared with the Tracks): as a poster is printed
    pairing, each page load deals the instrument one of eight hand-curated combinations, an ink per role: labels, visual, sound, time, tempo (bpm and
    key), metronome, loop (↻ on) and flip (the mark's sparkle and breath, the metronome's reduced-motion beat).
    Inks are the poster inks that read on the #141414 panel at 4.5:1 or more: sunny, white, skyblue, pink, gold,
    hotpink, grass; vermilion stays record's alone. A ninth role, on, lights what is selected (below). Neighboring parts never share an ink. Labels print as a
    tint of their ink just strong enough to read at 3:1 (an ink that needs more than 62% cannot be a label ink).
    The mark, ▶ and the rail icons stay white. A load never repeats the last load's deal (sessionStorage
    `note.display-deal.v1`); `?deal=<id or index>` pins one. The scene's color no longer touches the face.
    Each palette provides six background and text pairs (`NoteDeal.current.tracks`). Text has
    at least 4.5:1 contrast against its block. Each block has at least 3:1 contrast against the band.
    [Palette rules](src/ui/palette.ts) keep the colors distinct and reserve vermilion for recording.
    [Palette tests](tests/note-deal.cjs) cover all eight presets.
    A colored case brings its own three screen inks and its track inks, six for dark and six for light. Black keeps the page's random deal.
    [Case tests](tests/case-colors.cjs) hold each case's contrast.

  | Part | Shows | Opens (the real button laid over it) |
  | --- | --- | --- |
  | `about` | the NOTE mark, white, sampled from `assets/note-logo.svg`'s geometry | About (`#about-toggle`, design-system.js / release-ui.js) |
  | `scene` | "visual" (label) over the scene name | the Visual panel (`#scene-browse`, scene-shell.ts) |
  | `sound` | "sound" (label) over the instrument's name, with the armed track number in multitrack songs when the keys play an instrument | Sound (`#audio-toggle`, `panel-doors.ts`) |
  | `time` | the time code, m:ss.t, the one big figure, in the deal's time ink: the looper's position, or a recording take's elapsed time (on the narrowest phones "time" over it in the small figures) | nothing |
  | `tempo` | "bpm" over the tempo, then "key" (or "note", the sounding note) over its value, in the deal's tempo ink: one group, so the key shows whenever the tempo does | Play at Key & tempo (`#hud`, `panel-doors.ts`; `#play-toggle` stands behind it) |
  | `click` | a dot-matrix metronome (15×17 dots at the small face's pitch: a tapered body, a pendulum from a pivot near the foot with a 3×2 weight). Off: dim (white at label strength) and still, the arm upright. On: lit (body white, arm and weight in the deal's metronome ink), the arm swinging ±25° with the click's own beat clock (`__vizi.clickBeat`), at its extreme on each beat, eased as a pendulum (cos) and re-rasterized on the grid each frame; reduced motion keeps it upright and flips the weight's ink on each beat | toggles the metronome (`#rail-metronome`, design-system.js; main.js writes its aria-pressed, the same setting as Play → Key & tempo → Click) |
  | `rec` `play` `loop` | three flat key caps (#1c1c1b, radius 6, no bevel), each its own zone: ○ (● solid vermilion while a take records, a vermilion ring while it starts), ▶ (■ while the tracks run; quiet with nothing to play), ↻ (the deal's loop ink when on, white 50% when off) | the record menu, or stop and save the take while one records; play or stop the tracks (■ twice: back to the start; ■ while a take records ends it); the loop toggle (`#display-record` with aria-expanded and aria-pressed, `#display-play`, `#display-loop` with aria-pressed; transport-ui.js) |

  - **The mark** is never drawn by hand: the SVG's rectangle and ring are sampled onto the matrix (a dot is
    lit within half a stroke of a path), two mark dots per text dot so it reads as the mark at the content
    height.
  - **Data** comes through events, never by reading other surfaces' DOM: `note-scene-shown` (scene-shell.js:
    name, look), `note-readout` (main.js: note, bpm, key, sound; `__vizi.readout` for the
    current values; sound from `selectInstrument`), `#rail-metronome`'s aria-pressed and `__vizi.clickBeat`
    for the metronome, and the looper: its publish for the caps and
    `looper.position` for the time code (seconds = position × 60 / bpm: it counts while the loop records or
    plays, from 0 through the first take, holds when stopped, and is 0:00.0 after a clear; while a recording
    take runs it shows the take's elapsed time instead). Names are
    reserved from the scene catalog and `NoteInstruments.list`, so a change never moves the parts.
  - **Record** (●): it opens the record menu (`#record-menu`, design-system.js), anchored above ●:
    **Film + sound** or **Sound only**, each with its line, × and Esc (`NoteUI.layer`). Choosing one closes the
    menu and starts that take (main.js's recorder), and with it a tracks pass into the armed track (the first
    take when the tracks are empty, else an overdub from where they stand; the band need not be open). While it
    records, ● is solid vermilion and the time code shows the tracks' position (the take's time until the first
    note); pressing ● (or ■) keeps the pass as a layer, stops the transport, and stops and saves the take, and
    Recordings opens on the website. No menu while recording. One record: there is no other. main.js reports the take with
    the `note-recording` event; `#record-status` in the menu is the live region. The record
    menu's **View recordings** opens Recordings on the website.
  - **Loop** (↻, on by default, remembered in `note.tracks-loop.v1`): on, playback repeats; off, it plays
    through once and stops at the end of the loop (`looper.setLoop`). With it off an overdub runs on past the end like
    tape and lengthens the loop to whole bars when it is kept; turning ↻ on mid-overdub keeps that pass and overdubs on,
    looping. The looper publishes the change, and the cap, the cycle bar and the Display follow.
  - **Motion** (`NoteDisplay.animators`): one system. Each moving part is an animator, a pure function of time,
    state and the output level that returns a dot frame on the part's grid, so modes can be added later:
    ● recording (solid, a darker dot round its edge once a bar), ■ running (a soft band of darker dots sweeping it
    once a beat), ↻ on and running (the bitmap turned once per loop cycle, head leading), the NOTE mark (at rest
    a sparkle of the deal's flip ink along its outline every 8s; while the output sounds its center takes that ink
    with the level), the metronome (above), and the rail icons. A cap whose glyph changes presses in (its dots
    fill from the center over 200ms). One frame loop (the Display's) runs the fades, the animators, the icons and
    the host's per-frame work, only while something moves; the host passes its clocks (`opts.clock`: the
    metronome's and the tracks' beats) and the output level through main.js's one seam, `__vizi.outputLevel()`
    (an analyzer tapped off the pre-master bus). Reduced motion keeps every part static. Flat inks, no glow.
  - **Labels** ("visual", "sound", "bpm", "key", "note") print in their own micro face (`MICRO`: lowercase, a
    4-dot x-height against the values' 5, three dots wide, m five) at the values' pitch, on the same baseline, a
    step smaller; values are unchanged.
  - **Hover** (pointer only: not touch, not focus, which keeps the ring): every part, cap and rail icon has its
    own animation through the animators (`ANIMATORS.hover`, the caps' and icons' frames, `ICON_HOVER`), 480ms in
    and played back on leave, still at both ends so it settles on the static glyph: visual ripples, sound bounces
    like a wave, the time code's digits roll, bpm pulses and the key wobbles, the metronome swings once (even off),
    ● draws in clockwise, ▶ streams right, ↻ turns once, the Mixer's faders slide, Tracks' parts slide,
    Library's takes drop in, the keys press in turn, the Display's parts back on the rail too (sound's wave travels
    a period, the tempo's ♩ ticks twice, the click swings once), and the mark plays a logo sequence. None under
    reduced motion.
  - **Logo library** (`LOGO`): disassemble (the ring and box fly apart into dots and come back), notes (the dots
    regroup into ♫), shapes (circle, square, triangle), rain (the dots fall column by column and re-stack), pulse
    (four beats at the tempo, each a small swell and a flash to full white over a dimmer rest), sparkle (a run of
    brighter white along the outline). Dots move between grid positions, eased and rounded. The mark stays in its
    own white throughout (motion, not color). One at random on hover; one every 20–40s at rest (never
    while recording; timers only between them, no frames); while the music plays the mark rests a little dimmer
    and its center brightens with the level, and now and then it pulses on a downbeat. `display.playLogo(name)`
    plays one.
  - **Selected** (the deal's `on` ink, NoteDeal): a lit cap's glyph prints in its ink on a face of that ink at 20%
    over the cap (`NoteDeal.face`, flat): the rail icons when their panel or band is open or the keys show (on
    ink), ↻ when on (loop ink), ● recording (vermilion) or with its menu open (on ink). The Display part whose
    panel is open, and the metronome while on, sit on a plate of their ink at 20% over the panel. Every lit glyph
    reads at 3:1 or more on its face (`tests/note-deal.cjs`).
  - **States, by ink alone:** at rest every value prints at full ink and the labels at their own tint; under the
    pointer, or while its panel is open, a part's quiet labels (and a cap's quiet glyph) lift; held down it dims
    flat to 60%. There are no
    tiles, blocks, boxes or dots. Focus is the house ring around the part's zone (the door's own outline).
  - **Doors** (transport-ui.js): the five doors and three caps keep their ids, owners and ARIA, stay in the rail in visual
    order (tab order follows the picture), and are laid transparent over `display.zones()`, re-placed on the
    `note-display-zones` event and on resize. Their words are never shown over the Display.
  - **Fit**, widest first: everything at its natural width (1440: about 970px); then the pitch steps down
    (1280); then the scene name is cut (1100). Only when a part cannot keep a 44px target is it dropped,
    sound first (1000, 961, 720), then on phones the click and the tempo with its key (390px), and its button
    comes back to the rail right after the Display (`.rail-word`) as a dot-icon cap in the Mixer's family
    sound a sine wave, the tempo a tempo mark (♩=, opening Play at Key & tempo as the part did),
    the click the Display's metronome on ten rows (off dim and upright, sounding lit and swinging with the click,
    armed lit and still; lit in the metronome's ink). Doors before readouts: next the time code steps down to
    the small figures under a "time" label (320px at 2x, 360px at 3x) and then goes, before the scene or the
    mark would leave; so a phone's rail is one row of seven caps. The key never goes while the tempo shows; the
    transport's caps always stay. `el.dataset.fit` names the choice.
- **Mixer** (`src/ui/panels/mixer-panel.ts`; opened by the rail's Mixer, `#mixer-toggle`): the channel strips in the
  side panel, on the desktop and the website, docked only. A strip for each track the song uses, Drums (desktop, while the song has
  drums) and Master (white, "All sound"), a hairline between. Each strip has the same slots: a chip in the strip's ink
  (a track's `NoteDeal.current.tracks` pair; Drums its kit's pattern ink) with the name and the instrument in muted
  12px; compact kit knobs High, Mid and Low (±12 dB) and, on the tracks, Pan; Mute and Solo latches (bound to the
  Tracks headers' state) and Reset; the kit fader with its meter, and the level in a small window. The fader is one
  `role=slider` over the whole column: a press on the cap drags it from where it was grabbed, a press on the track
  jumps it there first; Shift is fine, Esc puts the value back, the wheel moves it, double-click is 0 dB, and
  Up/Down (0.5 dB), PageUp/PageDown (3 dB), Home (+6), End (off) and 0 (unity) step it. The engine
  (`__vizi.mixer`: get, set, reset, meter; the `note-mixer` event) holds the values: the strips write through set()
  and follow note-mixer. The meter is read about 20 times a second only while the Mixer shows, and is hidden under
  reduced motion. Without an engine mixer the strips show disabled with a line saying so.
  A song's shared channels (desktop, none at first; Add → Shared channel) are strips between Drums and Master, white
  like Master, with Low cut, Pan, Mute, Solo, Reset and the fader in the slots every strip has. What a track or the drums
  send them are compact knobs on one plate under its effects, shown only while the song has a shared channel.
  A knob whose control is automated has a dot by its label, stands where its lane is now and does not turn; the panel's
  display says why.
- **Tracks band** (`#tracks-band`, `transport-ui.js`): the casing itself, no edge or corner of its own.
  `--tracks-h` is `clamp(276px, 36vh, 340px)`
  (312px at 701–960, 284px on phones), tall enough to letter the notes.
  - Two columns: the track headers, then the lanes to the band's edge. The band has no words of its own: the
    Display's caps are the transport (● ▶ ↻), and the looper's messages go to a visually hidden live region.
  - Color: the load's deal (`NoteDeal.current.tracks`, note-deal.js): each track is a curated poster pair,
    a block ink and its letter ink, which ink the notes, the parts, the take badges and the header's swatch
    (`view.trackInks()`). The cycle bar wears the deal's loop ink, as the Display's ↻ does. `?deal=<id>` pins one.
  - Left, one header per lane (224px; 132px on phones), a tile aligned to it (`NoteTimeline.RULER`/`GAP`). The
    identity on the left: a 10px swatch of the track's block ink and the name (14/500 Helvetica), and under the
    name, in line with its text, the instrument (12, muted; `__vizi.trackInstrument(t)`: the track's own, else
    the selection's). The caps flush right in two rows, M S over Q ⋯, each row centered on the text beside it.
    Clicking the header (or its name) selects the track, the record target (`looper.arm`): the swatch fills, the
    name goes to full strength and the tile lifts to the selected lane's shade (white 5% on the casing, radius
    10), so header and lane read as one row. The swatch is a ring at rest, breathes a vermilion ring while that
    track records, and is dotted when muted. Clicking the instrument selects the track and opens the Instrument
    Menu (two columns, the track's checked); a choice goes through `__vizi.setTrackInstrument`, so on
    the armed track the Display's sound and the Sound panel follow.
  - Caps: the Display transport's flat keys (#1c1c1b, radius 6, no bevel), 26px tall, 12/500 labels, each in
    a 44px target; the targets abut, so the caps stand 10px apart and the rows 8px apart.
    **M** mutes (lit skyblue with navy), **S** solos (lit sunny with offblack; the other track's notes dim),
    **Q** shows the track's quantize (**–**, **¼**, **⅛**, **1/16**; the value at full strength when on) and
    opens its Menu, **⋯** opens the track's options Menu: the track's takes (a titled group per take group), Copy ·
    Paste · Duplicate · Split · Delete (with their keys; off when they do not apply), Cycle to selection · Fit whole song ·
    Keyboard shortcuts, Undo · Redo, on the desktop Export audio… and Export MIDI…, and last, in danger, Clear
    Track n and Clear all. Phones show the name over M · S · ⋯; the instrument and Quantize's choices join the ⋯ Menu.
  - Menus: every list is a kit Menu (`openMenu`, `kit.ts`, screen form: matrix rows on a window, the chosen row an
    inverse plate; shortcuts right-aligned; danger items last) dropped from what opened it (a cap, the instrument, a
    take badge; up when it would not fit below) or at the pointer. A right-click on a track header opens the same
    ⋯ list, and on a part its take group's takes alone. Arrows move, Esc returns to the opener, Tab or a press
    outside closes. A pointer opening leaves focus alone; keys move it in. An entry ends in "…" only
    when something more is asked before it acts (a name, a file, a choice, a yes): "Rename…", "Delete kit…", but
    "Delete song", which acts at once. "Keyboard shortcuts" opens the Help
    panel on the desktop and the band's own sheet of keycaps on the website. An audio track's word opens its input
    sheet (`.tracks-sheet`, a dialog of kit controls: the MIDI · Audio selector, a display, the device picker, Look
    again, the channels picker, Stereo / Left only / Right only, the Monitor latch and the latency trim window).
  - The tools, in the ruler's row (phones: none; pinch zooms). Over the headers, zoom: **−**, the house slider (a
    1px track, a 2px thumb; log scale, ¼× to 4×) and **+**; the caps and ⌘= ⌘− zoom about the playhead, ⌘0 fits the
    song (bar 1 to its end and a bar), ctrl/cmd + wheel and a pinch about the pointer. At the lanes' right, in a
    column that starts level with the first lane (the ruler's row above it stays empty, so it never joins the rail's
    keys; a short band slides it up only as far as its keys need),
    **Count-in –/1/2** (a cap cycling the bars of clicks before a recording from a stop: `__vizi.countIn`; the value
    full strength when on) and **Follow** (lit while the view follows the playhead; remembered in
    `note.tracks-follow.v1`). Beside them the toast: a line of 12 muted on the caps' grey that says what a key did
    the eye may miss ("Track 1 cleared · ⌘Z to undo"), holding about 2.5s and fading on its own.
  - Selection, one kind at a time, in the ring ink (sunny, or white when a track's block is sunny): **a track**
    (click its header: it is armed and its tile and lane are ringed; Delete clears it), **a part** (click its strip
    or its body: its block is ringed), or **notes** (below). Esc deselects (an open menu's Esc comes first).
  - One command layer: the keys, the menus and the caps run the same commands (`view.run`, `NoteTimeline.Edit`); each
    change is one looper call, one undo step. The keys, while the band is open and focus is not in a field, a menu, a
    panel or the piano (Space and Return also leave a focused control its own): Space play/stop; Return (or Home) to
    the start; C cycle on/off; Delete/Backspace delete the selection; ⌘Z, ⇧⌘Z undo, redo; ⌘A select all notes (of
    the selected track); ⌘X, ⌘C, ⌘V cut, copy, paste at the playhead (notes on the grid, parts on the bar) onto the selected
    track; ⌘D duplicate (right after); ⌘E split the part at the playhead (⌘T is the browser's); arrows nudge notes;
    ⌘= ⌘− ⌘0 zoom. Plain letters other than C stay the computer keyboard's notes (A–', Z X octave).
  - Right of them, the lanes (`NoteTimeline`), active only while the band is open. They draw only what
    records: no free view of the notes you play.
    - A fixed timeline from bar 1, about four bars across at 1440 (a 16th is ~15px). The playhead (2px
      cream, its disc in the ruler ticking with the beat, vermilion while recording) moves; with Follow on the
      view follows it from 75% of the width, pinned there, and eases back when the loop wraps. A wheel or a
      one-finger drag scrolls and pauses the follow until play starts again.
    - The ruler: on top the cycle bar (the looper's cycle, `looper.cycle`; the deal's loop ink with ↻ on, white 20%
      off) with a grip tab at each end. In its strip (the top 20px): drag an end to resize it, its body to move it,
      or across empty ruler to draw a new one, all in whole bars, previewed, set on release (`setCycle`); Esc drops
      the drag. Below, bar numbers (fainter past the end); a click there locates to the nearest beat; bar 1's
      number, Home or Return go to the start, and so does a second ■ straight after a stop.
    - The lanes split the height by `view.split` (Track 1's share, .2–.8): drag the divider between them
      (row-resize cursor), double-click it to even them; remembered in `note.tracks-split.v1`, and the headers
      follow.
    - Lanes: a faint strip each (white 3%, the selected one 5%), the past-the-end part a shade darker.
      Piano-roll rows, black-key rows a shade darker. A lane has a row per semitone over its pitches (a
      semitone of air each side, rows ≤15px) while rows stay ≥11px; a wider range keeps only the rows of
      the pitches it uses, in pitch order, so every note keeps a readable height.
    - Parts: each pass is a rounded block (radius 6) of its track's block ink at 14% (7% muted) with a 14px top
      strip at 30%, its handle: drag it to move the part (bar steps, beat steps when zoomed in, alt free; into the
      other lane to change track), shown as a ringed block where it would land with an offset label ("+1 bar ·
      Track 2"), the original faint. The strip's right end is the loop handle (a small loop glyph in the ink; e-resize
      cursor): drag right to repeat the part, whole parts, shown as dashed ghosts with "×3" (`regionLoop`).
      The pass being recorded grows at the playhead. Takes: looping passes over an
      overdub become a take group, and a group shows only its active take, so passes never pile up; its part
      carries a badge in its strip, "2/3" (10/600 letter ink on a block-ink chip, radius 4, held in view at the
      part's left), that drops the takes (Take 1, Take 2 … the active one dotted:
      `looper.chooseTake`). While a looping overdub records, each wrap starts the live pass fresh.
    - Notes: flat blocks of the block ink, one row tall, as long as they last, radius 3.5, a pixel apart on a
      row; the letter (11/600) in the letter ink inside, or in the block ink just after a short note when its row
      is clear. The sounding note lights in the playhead's cream with its letter-ink letter (every deal's letter
      ink is dark, so the old swap to the pair would vanish on the band). Velocity is not drawn: opacity steps
      muddied the poster inks. Muted: dotted outlines, no letters. Notes kept past a shortened cycle are dimmed
      (silent).
    - Editing (GarageBand-like; `NoteTimeline.Edit`, the looper makes every change): click a note to select
      it (a 1.5px ring a hair outside, sunny, or white when a track's block is sunny; the bar keeps its inks), shift-click to add or remove, drag on an
      empty lane or a part's body for a marquee (a faint cream frame; shift adds; a click there selects the
      part, or nothing). Drag notes to move them: the grabbed one
      snaps to the track's grid (its quantize, else a 16th; alt is free), up and down by semitone (a row of
      the lane as it was, a row added where the pitch needs one), its pitch and octave shown beside it. Drag
      a note's right edge to resize (the end snaps). Double-click an empty lane to add a grid-long note on
      that row. Delete/Backspace deletes, arrows nudge (←/→ a grid step, ↑/↓ a semitone, shift an octave),
      cmd/ctrl+Z and shift+cmd/ctrl+Z undo and redo. Cursors: move over a note, resize at its right edge.
      Every gesture is one looper call (one undo step) on release; Esc, a canceled pointer, lost capture or
      the window losing focus drops it with nothing changed. Playback keeps running. Touch: tap selects,
      drag moves, a drag on an empty lane scrolls, two fingers zoom.
  - **Automation** (the curve key by the zoom, desktop): a row for every track, Drums, shared channel and Master, one
    lane each. A click on the row's name opens a Menu of what the lane can show: Volume, Pan, Reverb, Low cut, the sends,
    and each effect, which opens its own controls. A dot marks what has points, in the Menu and by the control's name
    while another control with points is not shown. Points, drags, fades and Duck are the same on every lane.
  - It is a mode toggled by **Tracks** (like Hide keys), remembered in `note.tracks-open.v1`. It is not a
    `NoteUI.layer`: Esc does not close it, and opening a panel leaves it open. Its menus are
    (non-exclusive) layers, so Esc closes them back to their cap before it reaches a selection.
  - Notes may overlap on a row, as in GarageBand: a note that starts inside another is set off by a hairline of
    the casing at its start. Same-pitch notes that overlap sound as one held note until the last of them ends.
  - One looper (`note-looper.js`): every control (the caps, the headers, the menus, the lanes, keys and the take's
    pass) changes it through its API, and every word, light and cap follows its publish. Its history keeps up to
    `NoteLooper.HISTORY` steps and notes. While an overdub records, deleting every note keeps the pass running.
- **Progress bar** (`#keys-progress`): 3px of `--scene-accent`, flat, along the top edge of `#console`,
  filling with the looper's position in its length while a loop exists (a stopped loop keeps its place); hidden with no loop. The Display's frame loop serves it
  and the time code (transport-ui.js's update(), as `opts.onFrame`).
- **The kit** (`src/ui/kit.ts`, `styles/kit.css`): one implementation of each control; every panel is built only from
  these. A kit root takes the page's deal inks through `dealKit(root)`. Each control reports itself on the panel's
  display while touched (`data-label` on rows).

  | Control | For |
  | --- | --- |
  | `key`, `iconKey` | an action (36px; compact 28px; a matrix icon on an icon key); `primary` is a solid `on` key, at most one per page; `danger` |
  | `latch` | on/off, a key with a lamp, lit when on; the label is the noun ("Click"), never the state |
  | `selector`, `octave` | choose one; the lit plate glides to the chosen option; `octave` is a root note laid out as one octave |
  | `windowed` | a number you set, in a `--note-window` window in matrix figures, with minus and plus; drag or type |
  | `picker`, `pickerForSelect` | choose from a list: a key showing the value, opening a Menu |
  | `knob`, `knobForRange` | a continuous amount; standing or compact; drag, Shift fine, arrows, a click on the value types it, double-click resets |
  | `fader` | a level: a track, a key-faced cap and a meter |
  | `field` | text and search |
  | `row`, `list` | an item in a list; the open or chosen row is a lit plate with a lamp; keys at the right |
  | `reading`, `path`, `keycap`, `readout`, `display` | values: a reading, a file path, a key's legend, a matrix readout, the panel's screen |
  | `section`, `labelled`, `columns`, `scroller` | layout: a titled section over a hairline, a label over a control, two columns that stack, a scrolling body with a flat 2px thumb |
  | `openMenu`, `contextMenu` | every pop-up list: `MenuItem` is `{label, shortcut?, checked?, danger?, disabled?, hint?, run()}`, `{title}` or `'-'`; opened in screen form by default |

  Radii: key 6, window 6, menu 10, panel 28. Keys in a group sit 2px apart. Spacing in 4s. Nothing is written in
  an ink: the roles come from the deal (Material and tokens).
- **Side panel shell** (`side-panel.ts`): a head 56 high with the title (18/500), the page selector, the panel's own
  keys, Pop out and Close as icon keys, always in that order; under it the panel's display (the same family as the
  rail's Display: at rest the panel's state, while a control is touched its name, a large value and a short hint);
  then the scrolling body. There is no foot. Esc inside a panel closes its menus and inline edits first, then
  returns focus to the scene. A panel remembers its last page (`note.side-panel-pages.v1`).
- **Panels** (`src/ui/panels/`, registered in `panel-registry.ts`; a row says `desktopOnly` or `webOnly`):

  | Panel | Where | What it holds |
  | --- | --- | --- |
  | Play (`play-panel.ts`) | both | pages Key & tempo (tempo as a hero window, dragged, typed or stepped with Up/Down, Tap, Click latch, mode, root octave, scale) and Chords |
  | Sound (`sound-panel.ts`) | both | the instrument as a list of rows, its knobs, its pad and Mute; on the website a head key "Audio & MIDI" |
  | Mixer (`mixer-panel.ts`) | both | the channel strips, above |
  | Drums (`drums-panel.ts`) | desktop | pages Pattern and Song; the pattern name, numbers and the step grid of ink blocks; the "Keys play" switch (the keys play the instrument unless drums are chosen) |
  | Library (`library-panel.ts`) | desktop | the songs: Field "Find a song", the primary key "New song", rows (open song lit), more Menu (Rename…, Export…, Delete song) |
  | Settings (`settings-panel.ts`) | desktop | pages Audio, MIDI, DAW, Video Out, Export, Assistant, Skills, Look, General |
  | Help (`help-panel.ts`) | desktop | pages Playing and Keyboard shortcuts; it has no display |
  | Recordings (`recordings-panel.ts`) | website | the takes as kit rows with a Play latch, a more Menu (Rename…, Download formats, Delete) and a Select latch with Download and Delete keys |
  | Audio & MIDI (`audio-midi-panel.ts`) | website | the browser's input, output test and MIDI keyboard; opened from Sound's head key or the rail's "Input on" indicator |

  Play, Sound and the website's views are built before `main.ts` evaluates and wait in the hidden `#panel-park`, so
  the ids the instrument's modules read keep resolving; the panel moves them in when it opens. The rail's Library
  opens the Library on the desktop and Recordings on the website, and a saved take opens Recordings on the website.
  On the desktop Drums, Settings, Library and Help can pop out into a window of their own; Play, Sound and Mixer
  are docked only.
- **Tempo** (`#bpm-display`): Play's hero reading, a 44/300 window in the `tempo` ink. It can be dragged, typed or
  adjusted with Up/Down. Tap and the Click latch sit beside it.
- **Visual panel** (`src/ui/panels/visual-panel.ts`, opened by the Display's visual word):
  - The list: a row per scene, the newest first, the scene on screen lit. Choosing a row switches the scene live.
  - The star at a row's end, or the row's Menu, makes a visual a favorite. Favorites is a folder over System, in the
    order they were added; a visual shows once, and goes back to its place in System when its star is off. With no
    favorites the list is plain, without folders. The folders are Sound's (`src/ui/list-folder.ts`).
  - Next and previous go through the scenes as the list shows them.
  - Beside the list: the scene's Look and its subject, and its picture.
- **First run:** the first gesture unlocks audio. The first-run guide (`src/ui/first-run-guide.ts`) is a floating kit
  plate: a solid plate in the live deal's ink (`--deal-plate`, its type `--deal-plate-pair`) whose steps advance on what
  was done, with the close key and, under it, the skip key (an arrow). It runs once (`note.guide.v1`); Help → First steps
  ("Show the guide again") runs it again. The first-visit tour (`welcome-scenes.js`) still moves to the next scene
  every 30s but shows no label; any input stops it for good.
- **Scene notice** (`#scene-howto`): it carries only a scene's could-not-load notice.
- **Film guard:** while a film is recording, the first scene change only warns ("Switching
  scenes ends your film. Click again to switch."). A second request within 3s switches the scene.

## Scene catalog contract

`scene-catalog.js` is the only source of scene ids, names, order, posters, copy and looks.
It is plain data with no DOM, loaded in `<head>` and exposed as `window.NoteScenes`:

`list`, `panel` (the same scenes, the newest first), `byId(id)`, `index(id)`, `resolve(idOrAlias)` (aliases
such as `galaxy`, `nature` and `dance-floor`, plus legacy ids), `posterUrl(id)`,
`lookFor(id, values)`, `subjectFor(id, values)` and `groups` (descriptive only: Water,
Film, Worlds, Light; the panel does not show them).

- **Scene:** `{id, name, group, poster, tagline, accent, howTo, looks, subject?, index}`. The
  `ORDER` array sets `list`: the first visit's scene and the welcome tour's order. `PANEL` sets the
  Visual panel's order; a new visual goes to the front. `PROGRAMS` keeps MIDI
  assignments stable when the display order changes. In MIDI order the scenes are Constellation,
  Aquarium, Living Garden, Pool, Night Passage, Signal, Shimmer, Galaxy, Prism, Dance Floor,
  Cumulus, Murmuration, Blue Hour, Static, Halation and Whiskers.
- **Look:** `{id, name, values}`, with 2–4 per scene when present. Every look in a scene sets the same keys, so
  choosing one leaves nothing behind from another. A look never sets a subject key. The first look
  equals `main.js` `DEFAULTS`. A look is applied with
  `__vizi.applySceneSettings(id, {...__vizi.getSceneSettings(id), ...look.values})`.
  `lookFor` matches numbers within 0.001 and ignores subject keys; hand-edited values read as no look.
- **Subject:** `{key, label, options: [{value, label, values?}]}`. It is independent of the look. An
  option applies `values` when present (Pool's *None* is `{ducks: false}`), otherwise `{[key]: value}`.

**Add a look:** append `look(id, name, values)` to `LOOKS[scene]`. Set exactly the keys the
other looks in that scene set, using values the renderer's controls accept.
`node tests/scene-catalog.cjs` checks this against `DEFAULTS`, slider ranges, select and
segmented options, and the keys each renderer reads.

**Add a subject:** add `SUBJECTS[scene]`. Its keys must not overlap any look's keys.

**Add a scene:**
1. Build the renderer and register it in `src/core/scenes.ts` and the frame canvas rule.
2. Add the entry, its looks and any subject to `src/core/scene-catalog.ts`.
3. Append to `ORDER` and `PROGRAMS` and include the poster in `assets/scenes/` and `scripts/build-release.mjs`.
4. Update the counts and order in `tests/scene-catalog.cjs`, and the program-change list in `help.html`.

There is no other place to register a scene.

## Keyboard, MIDI and URL

| Input | Effect |
| --- | --- |
| A W S E D F T G Y H U J K O L P ; ' | Play notes (black keys on W E T Y U O P) |
| Z / X | Octave down / up |
| ⌘R | Record / stop (plain letters are always notes) |
| Esc | Closes the nearest thing: a value being typed or an open disclosure, else the most recently opened panel or popover (`NoteUI.layer`) |
| Tab / Shift-Tab | Menus; on the piano, Left/Right choose a key, and Space or Enter plays it |
| Up / Down on the tempo | ±1 BPM |

| MIDI | Effect |
| --- | --- |
| Note on/off | Play, quantized to the key/scale in In key mode |
| CC 64 | Sustain |
| CC 120 / 123 | All notes off |
| Program change 0–14 | Scene at that index in `PROGRAMS`. Higher numbers are ignored. The film guard applies. |
| Other CC | Dispatched as a `note-midi-control` event; nothing listens |

| URL | Effect |
| --- | --- |
| `?scene=<id or alias>` | Open that scene. This skips the first-visit tour. |
| `?scene=aquarium&look=opal\|original` | Aquarium Day / Night |
| `?scene=signal&mix=1` | Signal's portfolio footage (URL only) |
| `?mute=1` | Start muted (used by the test pages) |
| `?audioOnly` | No scene: the frame loop never runs (the interface stays) |
| `?sharedPool=0` | Skip the shared water pool and the tour |

## Accessibility floor

- Every rail word and cap is at least 44×44 (`--note-target`). Words use invisible
  padding. The rail never overflows, from 1440 down to 320px. Kit keys in panels are 36px high (compact 28px).
- Text contrast is ≥4.5:1 on the casing, including unselected (faint) words.
- Focus is visible: on the rail and in the scene a 1px `--note-text` outline, offset 3px, with a 2px radius; on a
  kit control a 2px on-ink outline, offset 2px. There is no white box.
  `release-ui.js` shows focus rings once a key that moves focus is used (Tab, arrows, Home, End,
  Esc), including after a click; playing notes and pointer input never show them.
- Tab order follows the picture: the rail (the Display's parts left to right: the mark, the scene, Sound,
  the tempo, the click, then record, play and loop; then the words), the Tracks band when open, then the keys.
- One writer per state attribute: panel-doors.ts owns aria-expanded on the doors of the side panel's panels (Sound, Play,
  Mixer, Library, Drums and the tempo part `#hud`, which opens Play); release-ui.js on ● (the record menu's aria-expanded); transport-ui.js on Tracks (from the band), on the caps' labels and aria-pressed, on
  `#hud`'s aria-label (tempo and key) and on the doors' placement (`style`, `.rail-word`) and
  `body.rail-wrapped`; scene-shell.js on the scene door (`#scene-browse`). `#record-status` is the one live region
  for takes. The sound word is named "Sound" with aria-pressed.
- Selectors use roving tabindex and arrow keys. Esc closes the nearest thing: inside
  a panel its menus and inline edits first, then focus returns to the scene; a layer (the record menu,
  About) returns focus to the element that opened it.
- The keys stay playable under every panel. The scene door's accessible name includes the
  scene, look and subject. `#scene-status` and the scene notice (`#scene-howto`) are polite live regions.
- Under reduced motion, all interface motion is off. The scenes still animate.

## File ownership

| Concern | File |
| --- | --- |
| Tokens | `instrument-tokens.css` |
| The case's color and shade: its inks, the choice, before the first paint, its Settings page | `src/ui/cases.ts`, `src/ui/look.ts`, `src/core/case.ts`, `src/ui/panels/look-settings.ts` |
| Markup, stylesheet and script order | `index.html` (every stylesheet is a static `<link>` in `<head>`; no script injects CSS) |
| Base styles (reset, loader, corners) | `base.css` |
| Keyboard band and key lighting | `keyboard.css` |
| Engine, settings, `DEFAULTS`, `applySceneSettings`, keys, MIDI, URL, recording, take rows | `main.js` |
| Scene registry, looks, subjects, order | `scene-catalog.js` |
| Scene readout, the door to the Visual panel, program change, unlock, scene notice, accent | `scene-shell.js`, `scene-shell.css` |
| Rail construction, the Display's seat (`#rail-display`), the About door and the click (Metronome) door, hidden scene sources, the record menu (anchored to ●) | `design-system.js` (`design-system.css`: legacy mechanics only) |
| Casing, frame, rail and readout styling, band layout | `instrument-frame.css` |
| Menu open/close, paging and popover mechanics (paints nothing) | `instrument-menus.css` |
| The kit: every control, the panel display, Menus | `src/ui/kit.ts`, `styles/kit.css` |
| The side panel host and shell (head, display, body, divider, pop out), its doors | `src/ui/side-panel.ts`, `src/ui/panel-doors.ts`, `styles/side-panel.css` |
| Every panel's registration (`desktopOnly`, `webOnly`) | `src/ui/panel-registry.ts` |
| The panels: Play, Sound, Mixer, Library (songs), Settings, Help; the website's Recordings and Audio & MIDI; Drums | `src/ui/panels/*.ts`, `src/ui/drums-panel.ts`, `styles/panels.css`, `styles/sound-fields.css` |
| The record menu (`#record-menu`) and About | `design-system.ts`, `design-system.css`, `release-ui.js` |
| Value entry for readouts (`NoteKnob.valueEntry`) | `note-knob.js` |
| The looper, the Tracks band, the Display's data and doors, the keys' progress bar | `transport-ui.js`, `transport-ui.css`, `note-looper.js` |
| The Display's face (dot-matrix) | `note-display.js`, `note-display.css` |
| The timeline well (ruler, cycle bar, piano-roll lanes, parts, playhead) | `note-timeline.js`, `note-timeline.css` |
| The keyboard band's casing (paper scenes light it like paper), the status line | `instrument-console.css` |
| The one panel system: layers, Esc, exclusivity, a press outside, `session.panel` | `src/ui/layer.ts` |
| The Sound panel's controls (instrument, character, key, tempo) | `src/ui/sound-controls.ts` |
| Shared interface vocabulary: the gliding light, arrow-key travel | `note-ui.js`, `note-ui.css` |
| Menu keyboard navigation, About, recovery overlay | `release-ui.js`, `release.css` |
| First-visit tour | `welcome-scenes.js` |
| First-run guide | `first-run-guide.ts` (its plate ink: `plateInk` in `kit.ts`) |
| Reveal after first frame | `note-intro.js` |
| User help: the Help panel on the desktop; `help.html` on the website, linked from About (`#about-help`) | `help-panel.ts`, `help.html` |

## Adding UI

New interface is built only from the kit (`src/ui/kit.ts`; its header documents each control), the tokens in
`instrument-tokens.css` and `styles/kit.css`, inside a panel registered in `src/ui/panel-registry.ts`. A new
surface is a panel (a `SidePanel` with an id, a title, pages if it has them, a display and a body), not a card,
popover or layer of its own. Never write an ink into the kit: take it from the live deal by role. Link any new
stylesheet in `<head>` (and list it in `scripts/build-release.mjs`), never inject CSS from a script, and never add
a token fallback.

- **A choice** is a `selector` (a few options), a `picker` (a list, or a long one) or a `list` of `row`s (items
  with keys); never a row of words. A yes/no is a `latch`; an action is a `key`.
- **A pop-up list** is `openMenu` (or `contextMenu` for a right-click, the same list as its ⋯ key). Items are
  `{label, shortcut?, checked?, danger?, disabled?, hint?, run()}`, `{title}` or `'-'`, danger last. A menu takes
  lists only; a sheet of controls is a dialog (`.tracks-sheet`).
- **A hint** goes on the panel's display through the control's `hint` option, not on the panel as a sentence.
- **Older surfaces** still use `window.NoteUI` (`note-ui.ts`; its header documents the API): the gliding
  light (`NoteUI.light`), arrow travel (`NoteUI.rove`, `NoteUI.choice`) and layers for what opens over the
  instrument (`NoteUI.layer({el, isOpen, close})`: it closes the others when it opens, and closes on Esc with
  `close(true)`, which must return focus to the control that opened it; do not add another Esc handler).

## Checks

Run `npm test` for the palette and scene catalog checks. For the standalone gallery, follow [the toolkit tests](packages/README.md). Use `npm run test:ui -- kit` for the in-app controls after building the app interface.
