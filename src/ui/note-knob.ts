/* Knob component used by the Sound panel and the Mixer, and the readout that edits a value (valueEntry).
   Drag behaviour ported from field-ui.js:118-158 (pointer capture, divisor 160 / 1600 with Shift). */
/** enhance()'s options. */
export interface KnobOptions {
  /** The id of the hint that describes the knob's gestures. */
  describedBy?: string;
  /** The value as spoken (aria-valuetext). */
  format?: (value: number) => string;
  /** A press held still for 550 ms: the value is put back first. */
  onLongPress?: (event: PointerEvent) => void;
  /** A double-click. */
  onReset?: () => void;
}
export interface Knob { sync(): void }
/** valueEntry()'s options. */
export interface ValueEntryOptions {
  readout: HTMLElement;
  label?: string;
  /** Text to a value in the control's units, NaN when it is not one. */
  parse?: (text: string) => number;
  /** The validity message for a refused entry. */
  invalid?: string;
  /** For a control that is not a native range (input null): commit a value (it clamps). */
  commit?: (value: number) => void;
  disabled?: () => boolean;
}
export interface ValueEntry { button: HTMLSpanElement; edit(): void; sync(): void }
export interface NoteKnobApi {
  enhance(input: HTMLInputElement, opts?: KnobOptions): Knob;
  valueFromDrag(start: number | string, dx: number, dy: number, min: number | string, max: number | string, step: number | string, fine: boolean): number;
  valueEntry(input: HTMLInputElement | null, opts: ValueEntryOptions): ValueEntry;
}
interface KnobDrag { id: number; x: number; y: number; startX: number; startY: number; raw: number; startValue: number }

export const NoteKnob: NoteKnobApi = (function () {

  // Pure: given a starting value and a pointer displacement (dx right, dy down),
  // returns the resulting value clamped to [min,max] and snapped to step.
  // fine=true uses the Shift-held divisor (1600) instead of the normal one (160).
  function valueFromDrag(start: number | string, dx: number, dy: number, min: number | string, max: number | string, step: number | string, fine: boolean): number {
    min = Number(min);
    max = Number(max);
    var divisor = fine ? 1600 : 160;
    var raw = Number(start) + ((Number(dx) || 0) - (Number(dy) || 0)) * (max - min) / divisor;
    raw = Math.max(min, Math.min(max, raw));
    var s = Number(step) || 0;
    var snapped = s ? min + Math.round((raw - min) / s) * s : raw;
    return Math.max(min, Math.min(max, snapped));
  }

  function enhance(input: HTMLInputElement, opts: KnobOptions): Knob {
    opts = opts || {};
    var doc = input.ownerDocument || document;

    var dial: HTMLElement | null = input.parentElement && input.parentElement.classList && input.parentElement.classList.contains('field-dial')
      ? input.parentElement
      : null;
    var face: Element | null = dial ? dial.querySelector('.field-dial-face') : null;
    if (!dial) {
      dial = doc.createElement('div');
      dial.className = 'field-dial';
      face = doc.createElement('span');
      face.className = 'field-dial-face';
      face.setAttribute('aria-hidden', 'true');
      input.before(dial);
      dial.append(face, input);
    } else if (!face) {
      face = doc.createElement('span');
      face.className = 'field-dial-face';
      face.setAttribute('aria-hidden', 'true');
      dial.prepend(face);
    }

    input.setAttribute('aria-orientation', 'horizontal');
    if (opts.describedBy) input.setAttribute('aria-describedby', opts.describedBy);

    function sync() {
      var min = Number(input.min), max = Number(input.max), value = Number(input.value);
      var ratio = max > min ? Math.max(0, Math.min(1, (value - min) / (max - min))) : 0;
      dial!.style.setProperty('--turn', (-135 + ratio * 270) + 'deg');
      dial!.style.setProperty('--sweep', (ratio * 270) + 'deg');
      if (typeof opts.format === 'function') input.setAttribute('aria-valuetext', opts.format(value));
    }
    input.addEventListener('input', sync);
    input.addEventListener('change', sync);

    var drag: KnobDrag | null = null;
    var longPressTimer: ReturnType<typeof setTimeout> | null = null;
    var suppressClick = false;

    function clearLongPress() {
      if (longPressTimer) { clearTimeout(longPressTimer); longPressTimer = null; }
    }
    // While held, the drag follows the pointer on the window (the input captures it too where the browser
    // allows), so it keeps turning off the dial and always ends where the pointer is released.
    var view = doc.defaultView || window;
    function endDrag() {
      if (drag) {
        try { if (input.hasPointerCapture(drag.id)) input.releasePointerCapture(drag.id); } catch (_) {}
        view.removeEventListener('pointermove', move, true); view.removeEventListener('pointerup', finish, true); view.removeEventListener('pointercancel', finish, true);
      }
      drag = null;
      clearLongPress();
      dial!.classList.remove('is-dragging');
    }

    input.addEventListener('pointerdown', function (event) {
      if (event.button !== 0 || input.disabled || drag) return;
      event.preventDefault();
      input.focus({ preventScroll: true });
      try { input.setPointerCapture(event.pointerId); } catch (_) {}
      view.addEventListener('pointermove', move, true); view.addEventListener('pointerup', finish, true); view.addEventListener('pointercancel', finish, true);
      var startValue = Number(input.value);
      drag = {
        id: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        startX: event.clientX,
        startY: event.clientY,
        raw: startValue,
        startValue: startValue
      };
      dial!.classList.add('is-dragging');
      if (typeof opts.onLongPress === 'function') {
        longPressTimer = setTimeout(function () {
          if (!drag) return;
          input.value = String(drag.startValue);
          input.dispatchEvent(new Event('input', { bubbles: true }));
          input.dispatchEvent(new Event('change', { bubbles: true }));
          suppressClick = true;
          var evt = event;
          endDrag();
          opts.onLongPress!(evt);
        }, 550);
      }
    });

    function move(event: PointerEvent) {
      if (!drag || event.pointerId !== drag.id) return;
      var min = Number(input.min), max = Number(input.max), step = Number(input.step) || 1;
      if (longPressTimer) {
        var moved = Math.max(Math.abs(event.clientX - drag.startX), Math.abs(event.clientY - drag.startY));
        if (moved >= 4) clearLongPress();
      }
      var dx = event.clientX - drag.x, dy = event.clientY - drag.y;
      if (!dx && !dy) return;
      drag.raw = valueFromDrag(drag.raw, dx, dy, min, max, 0, event.shiftKey);
      drag.x = event.clientX; drag.y = event.clientY;
      var next = valueFromDrag(drag.raw, 0, 0, min, max, step, false);
      input.value = String(next);
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }

    function finish(event: PointerEvent) {
      if (!drag || event.pointerId !== drag.id) return;
      endDrag();
      input.dispatchEvent(new Event('change', { bubbles: true }));
    }
    input.addEventListener('lostpointercapture', function (event) { if (drag && event.pointerId === drag.id && event.buttons === 0) finish(event); });

    input.addEventListener('click', function (event) {
      if (suppressClick) { suppressClick = false; event.preventDefault(); event.stopPropagation(); }
    }, true);

    input.addEventListener('dblclick', function (event) {
      if (typeof opts.onReset === 'function') { event.preventDefault(); opts.onReset(); }
    });

    sync();
    return { sync: sync };
  }

  // A readout that edits its value: click (or Enter/Space) turns it into a text field; Enter commits (parsed by
  // opts.parse(text) -> a value in the input's own units, NaN when it is not one; clamped and snapped to the
  // input's step), Esc or a refused entry keeps the old value. The readout is wrapped in span.field-value, a
  // button named "Edit <label>: <readout>"; its owner calls the returned sync() after writing the readout. opts: {readout, label, parse, invalid (the validity message)}; a control
  // that is not a native range passes input null with opts.commit(value) (it clamps) and opts.disabled().
  function valueEntry(input: HTMLInputElement | null, opts: ValueEntryOptions): ValueEntry {
    var doc = (input || opts.readout).ownerDocument || document, readout = opts.readout, label = opts.label || 'Value';
    var parse = opts.parse || function (text: string) { var n = Number(String(text).trim()); return Number.isFinite(n) ? n : NaN; };
    var valueButton = doc.createElement('span');
    valueButton.className = 'field-value'; valueButton.tabIndex = 0; valueButton.setAttribute('role', 'button'); valueButton.title = 'Click to enter a value';
    readout.before(valueButton); valueButton.append(readout);
    function syncName() { valueButton.setAttribute('aria-label', 'Edit ' + label.toLowerCase() + ': ' + readout.textContent); }
    // The readout's owner writes it: on the input's own input event (after the owner's handler), and on sync().
    if (input) input.addEventListener('input', syncName);
    syncName();
    var editor: HTMLInputElement | null = null;
    function edit() {
      if (editor || (input ? input.disabled : opts.disabled && opts.disabled())) return;
      editor = doc.createElement('input'); editor.type = 'text'; editor.inputMode = 'decimal';
      editor.setAttribute('aria-label', label + ' value'); editor.value = readout.textContent;
      valueButton.classList.add('is-editing'); valueButton.append(editor); editor.focus(); editor.select();
      function close(commit: boolean, focus: boolean) {
        if (!editor) return;
        if (commit) {
          var raw = parse(editor.value);
          if (!Number.isFinite(raw)) { editor.setCustomValidity(opts.invalid || 'Enter a number.'); editor.reportValidity(); return false; }
          if (!input) opts.commit!(raw);
          else {
            var min = Number(input.min), max = Number(input.max), step = Number(input.step) || 1;
            input.value = String(Math.max(min, Math.min(max, min + Math.round((raw - min) / step) * step)));
            input.dispatchEvent(new Event('input', { bubbles: true })); input.dispatchEvent(new Event('change', { bubbles: true }));
          }
        }
        var done = editor; editor = null; done.remove(); valueButton.classList.remove('is-editing'); if (focus) valueButton.focus(); return true;
      }
      editor.addEventListener('input', function () { if (editor) editor.setCustomValidity(''); });
      editor.addEventListener('keydown', function (event) {
        event.stopPropagation();
        if (event.key === 'Enter') { event.preventDefault(); close(true, true); }
        if (event.key === 'Escape') { event.preventDefault(); close(false, true); }
      });
      editor.addEventListener('blur', function () { if (editor && !close(true, false)) close(false, false); });
    }
    valueButton.addEventListener('click', edit);
    valueButton.addEventListener('keydown', function (event) { if (event.target === valueButton && (event.key === 'Enter' || event.key === ' ')) { event.preventDefault(); event.stopPropagation(); edit(); } });
    return { button: valueButton, edit: edit, sync: syncName };
  }

  var api = { enhance: enhance, valueFromDrag: valueFromDrag, valueEntry: valueEntry };
  return api;
})();
export const {enhance, valueFromDrag, valueEntry} = NoteKnob;
