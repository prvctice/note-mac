# NOTE colour

Copy the built `color/` directory. This module runs in Node or a browser without a DOM, UI library or saved settings.

```js
import {palette, generatePalette, contrast, foreground} from './color/index.js'
const scheme = palette('sky')
const {name, bg, fg} = scheme.tracks[0]
console.log(name, contrast(bg, fg), scheme.ink('sound'))
const custom = generatePalette(42)
console.log(custom.tracks, foreground('sunny'))
```

- `colors` maps ink names to CSS colours. `palettes` lists the eight preset names.
- `palette()` defaults to Sunny. Each result has an `id`, six `tracks` with background and text colours,
  a `roles` map and an `ink(role)` lookup.
- `generatePalette(seed)` mixes track pairs while retaining a preset's role colours. A whole seed from 0 through
  4294967295 reproduces the result in this version. Without a seed, the number appears in the returned `mix-…` ID.
- `contrast(a,b)` returns a numeric contrast ratio. Use an ink name or a six-digit CSS hex colour.
  `foreground(bg, minimum = 4.5)` tries curated pairs first and throws if no candidate meets your threshold.
  Check colours again after blending or changing opacity.

Pass the whole result to `theme(panel, custom)` from the UI folder, or use the values directly.
In the gallery, click a swatch to copy its colour or choose **Copy CSS** for all six pairs and the role colours.
