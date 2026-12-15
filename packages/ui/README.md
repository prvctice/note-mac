# NOTE UI

Copy the built `ui/` directory beside an HTML file and serve both on localhost.
The theme applies to the supplied element. You can use a different theme for every panel.

```html
<link rel="stylesheet" href="./ui/style.css">
<div id="panel"></div>
<script type="module">
  import {theme, knob, readout} from './ui/index.js'
  const panel = theme(document.querySelector('#panel'), 'sky')
  const display = readout('50%', {ink: 'sound'})
  let value = 50
  const dial = knob({
    label: 'Level', min: 0, max: 100, step: 1,
    read: () => ({value, text: value + '%'}),
    input(n) {
      value = n
      display.set(n + '%')
      dial.sync()
    }
  })
  panel.append(dial.el, display.el)
</script>
```

The host owns the values. Read them through callbacks and call `sync()` when they change.
Use `repaintAll(panel)` after revealing a hidden panel.

| Export | How to use it |
| --- | --- |
| `key`, `iconKey`, `keycap` | Append the returned element directly. Pass a `run` callback to a button. |
| `latch`, `selector` | Append `.el`. Supply `on` and `set` for switches, or `options`, `value` and `choose` for selectors. |
| `knob`, `fader` | Append `.el`. Supply `read` and `input`. For the fader use `{db, text}` and the `FADER` scale. |
| Stereo meter | Give a fader a `meter()` callback returning `{level: [l,r], peak: [l,r]}` in dB and call `tick()` per update. The gallery simulates a signal. |
| `field` | Append `.el`. The text input is available as `.input`. |
| `figures`, `readout` | Append `.el` and update dot-matrix text with `.set(text)`. |
| `theme`, `inked` | Use a preset name or a palette object for a panel. Use `inked(element, 'sound')` for a single control. |

The gallery's **Code** buttons include working examples for the controls. If you use an app framework,
mount inside its element and clear any timers you create when unmounting.
