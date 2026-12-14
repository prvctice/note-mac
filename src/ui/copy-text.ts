/** Text onto the clipboard: the async clipboard where the page may use it, else a selected field's copy. Fails with
    `failure` (a plain sentence) when neither copied it. Settings → Assistant, the add-a-skill window and the update notice
    copy through here. */
export async function copyText(text: string, failure = 'It could not be copied.'): Promise<void> {
  try { await navigator.clipboard.writeText(text); return; } catch { /* the fallback below */ }
  const field = document.createElement('textarea'); field.value = text; field.setAttribute('readonly', '');
  Object.assign(field.style, {position: 'fixed', left: '-9999px', opacity: '0'});
  document.body.append(field); field.select();
  const done = document.execCommand('copy'); field.remove();
  if (!done) throw Error(failure);
}
