/* Settings → Look: the case's color, eight flat blocks of it, and its shade, dark or light. The choice is look.ts's (one owner, every window); this
   page only shows it and asks. */
import {h, reports, roving, checkRadios, section, selector} from '../kit.js';
import type {DisplayPart, Option} from '../kit.js';
import {CASE_IDS, CASE_NAMES, type CaseId, type Shade} from '../cases.js';
import {Look, NoteDeal} from '../note-deal.js';

export function lookSettings(changed: () => void) {
  const blocks = CASE_IDS.map(id => {
    // The color is the case's own token: the block wears the case, the button around it does not.
    const color = h('i'); color.dataset.case = id;
    const b = h('button', 'look-block', color); b.type = 'button'; b.dataset.color = id;
    b.setAttribute('role', 'radio'); b.setAttribute('aria-label', CASE_NAMES[id]);
    b.addEventListener('click', () => pick(id));
    reports(b, () => ({label: 'color', value: CASE_NAMES[id], ink: 'sound'}));
    return {b, o: {value: id, label: CASE_NAMES[id]} as Option<CaseId>};
  });
  const pick = (id: CaseId): void => Look.choose(id);
  const group = h('div', 'look-blocks', ...blocks.map(x => x.b));
  group.setAttribute('role', 'radiogroup'); group.setAttribute('aria-label', 'Color');
  roving(group, () => blocks, pick);
  const shade = selector<Shade>({label: 'Shade', even: true, value: () => Look.shade, choose: v => Look.chooseShade(v),
    // Black has no light shade.
    disabled: () => Look.case === 'black', options: [{value: 'dark', label: 'Dark'}, {value: 'light', label: 'Light'}]});
  const sync = (): void => { checkRadios(blocks, Look.case, false); shade.sync(); changed(); };
  const off = NoteDeal.subscribe(sync);
  const body = [section('Color', group), section('Shade', shade.el)];
  checkRadios(blocks, Look.case, false); shade.sync();
  return {
    body,
    rest: (): DisplayPart[] => [{label: 'color', value: CASE_NAMES[Look.case], ink: 'sound'}, ...(Look.case === 'black' ? [] : [{label: 'shade', value: Look.shade, ink: 'sound'} as DisplayPart])],
    dispose(): void { off(); },
  };
}
