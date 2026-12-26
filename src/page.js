// Runs in its own world beside the page: it sees the page's elements, but the page
// cannot see or change anything here. The value of this file is the `sm` object.
(() => {
  const refs = [];
  const known = new WeakMap();
  const refOf = (el) => {
    if (!known.has(el)) known.set(el, refs.push(new WeakRef(el)));
    return known.get(el);
  };
  const find = (n) => {
    const el = refs[n - 1]?.deref();
    if (!el?.isConnected) throw new Error(`[${n}] is not on the page any more; read it again`);
    return el;
  };
  const clean = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
  const short = (s, n = 120) => ((s = clean(s)).length > n ? s.slice(0, n) + '\u2026' : s);
  const ROLES = 'button,link,tab,checkbox,radio,switch,menuitem,menuitemcheckbox,menuitemradio,option,combobox,textbox,searchbox,slider';
  const INTERACTIVE =
    'a[href],button,input:not([type=hidden]),select,textarea,summary,[contenteditable=""],[contenteditable=true],' +
    ROLES.split(',').map((r) => `[role=${r}]`).join(',');

  const labelOf = (el) => {
    const by = (el.getAttribute('aria-labelledby') ?? '').split(/\s+/).filter(Boolean)
      .map((id) => el.getRootNode().getElementById?.(id)?.textContent).join(' ');
    const isField = el.matches('input,select,textarea');
    return short(
      clean(by) || el.getAttribute('aria-label') || (isField && [...(el.labels ?? [])].map((l) => l.innerText).join(' ')) ||
      (!isField && el.innerText) || el.getAttribute('placeholder') || el.getAttribute('title') ||
      el.querySelector('img[alt]')?.alt || el.querySelector('svg title')?.textContent || el.querySelector('[title]')?.title ||
      (el.matches('input[type=submit],input[type=button]') && el.value) || el.getAttribute('name') || '');
  };
  // By name as well, for a password field that a "show" button has turned into a plain one.
  const isSecret = (el) => el.matches('input,textarea,select') && (el.type === 'password' ||
    /(^|\s)(cc-\S+|one-time-code|(current|new)-password)(\s|$)/i.test(el.getAttribute('autocomplete')) ||
    /passw|passcode|cvc|cvv|card.?num|one.?time|(^|[^a-z])otp([^a-z]|$)/i.test(`${el.name} ${el.id}`));
  const INPUTS = { checkbox: 'checkbox', radio: 'radio', submit: 'button', button: 'button', reset: 'button', image: 'button', range: 'slider', file: 'file', text: 'textbox' };
  const kindOf = (el) => {
    if (el.getAttribute('role')) return el.getAttribute('role');
    if (el.matches('a')) return 'link';
    if (el.matches('select')) return 'dropdown';
    if (el.matches('input')) return INPUTS[el.type] ?? `textbox(${el.type})`;
    return el.matches('button,summary') ? 'button' : 'textbox';
  };
  const stateOf = (el) => {
    const s = [];
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') s.push('disabled');
    if (el.checked || el.getAttribute('aria-checked') === 'true') s.push('checked');
    if (el.getAttribute('aria-selected') === 'true') s.push('selected');
    if (el.hasAttribute('aria-expanded')) s.push(el.getAttribute('aria-expanded') === 'true' ? 'expanded' : 'collapsed');
    if (el.matches('select')) s.push(`= "${short(el.selectedOptions[0]?.text, 60)}" of ${el.options.length}`);
    else if (el.matches('textarea,input:not([type=checkbox],[type=radio],[type=submit],[type=button],[type=file])') && el.value)
      s.push(isSecret(el) ? '= (hidden)' : `= "${short(el.value, 200)}"`);
    return s.length ? ' ' + s.join(' ') : '';
  };

  const read = () => {
    const lines = [];
    let line = '';
    const flush = () => {
      if (/[^\s|]/.test(line)) lines.push(clean(line));
      line = '';
    };
    const walk = (node) => {
      if (node.nodeType === 3) return void (line += node.data);
      if (node.nodeType !== 1) return;
      if (node.matches('script,style,noscript,template,[data-conjure]')) return;
      const display = getComputedStyle(node).display;
      if (display !== 'contents' && !node.checkVisibility({ visibilityProperty: true })) return;
      const block = !/^(inline|contents)/.test(display);
      if (node.matches(INTERACTIVE)) {
        if (block) flush();
        line += ` [${refOf(node)}] ${kindOf(node)} "${labelOf(node)}"${stateOf(node)} `;
        if (block) flush();
        return;
      }
      if (node.matches('img')) return void (node.alt && (line += ` (image: ${short(node.alt, 80)}) `));
      if (node.matches('iframe')) return void (line += ` (frame: ${short(node.src, 100)}) `);
      if (node.matches('br')) return flush();
      if (block) flush();
      if (/^H[1-6]$/.test(node.tagName)) line += '#'.repeat(+node.tagName[1]) + ' ';
      if (node.matches('li')) line += '- ';
      const slotted = node.matches('slot') ? node.assignedNodes() : [];
      for (const kid of slotted.length ? slotted : (node.shadowRoot ?? node).childNodes) walk(kid);
      if (node.matches('td,th')) line += ' | ';
      else if (block && display !== 'table-cell') flush();
    };
    if (document.body) walk(document.body);
    flush();
    return { url: location.href, title: document.title, text: lines.join('\n') };
  };

  // A ring where Claude is about to act, for whoever is watching.
  const mark = (x, y) => {
    const ring = document.createElement('div');
    ring.dataset.conjure = '';
    ring.style.cssText = `all:initial;display:block;position:fixed;left:${x - 18}px;top:${y - 18}px;width:36px;height:36px;box-sizing:border-box;` +
      'border:3px solid #ff5f3c;border-radius:50%;z-index:2147483647;pointer-events:none;box-shadow:0 0 0 2px #fff8';
    document.documentElement.append(ring);
    ring.animate([{ transform: 'scale(1.8)', opacity: 0 }, { transform: 'scale(1)', opacity: 1, offset: 0.3 }, { opacity: 0 }], 900)
      .onfinish = () => ring.remove();
  };
  const bars = (display) => document.querySelectorAll('[data-conjure]').forEach((el) => (el.style.display = display));

  const locate = (n) => {
    const el = find(n);
    if (el.disabled) throw new Error(`[${n}] is disabled`);
    if (el.matches('select')) throw new Error(`[${n}] is a dropdown; use type with the option's text`);
    if (el.matches('input[type=file]')) throw new Error(`[${n}] picks a file; ask the user to do that`);
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    // New windows are blocked, so a link that wants one opens here.
    const link = el.closest('a[target]');
    if (link) link.target = '_self';
    const box = [...el.getClientRects()].find((r) => r.width && r.height);
    if (!box) throw new Error(`[${n}] has no size on screen`);
    const x = Math.min(Math.max((box.left + box.right) / 2, 1), innerWidth - 2);
    const y = Math.min(Math.max((box.top + box.bottom) / 2, 1), innerHeight - 2);
    bars('none'); // the hover bar must never catch this click
    let top = document.elementFromPoint(x, y);
    for (let inner; (inner = top?.shadowRoot?.elementFromPoint(x, y)) && inner !== top; ) top = inner;
    let hit = !top || top.contains(el) || [...(el.labels ?? [])].some((l) => l.contains(top));
    for (let p = top; p && !hit; p = p.parentNode ?? p.host) hit = p === el;
    if (!hit) {
      bars('block');
      throw new Error(`[${n}] is covered by <${top.tagName.toLowerCase()}> "${short(top.innerText, 80)}"; deal with that first`);
    }
    mark(x, y);
    return { x, y };
  };

  const local = /^(localhost|127\.0\.0\.1|\[::1\]|.*\.localhost)$/.test(location.hostname);
  // Returns true when the text still has to be typed.
  const focus = (n, text, keep) => {
    const el = n ? find(n) : document.activeElement;
    if (!el || el === document.body) throw new Error('nothing has the cursor; pass a ref');
    if (isSecret(el) && !local) throw new Error('that is a password, card or one-time code field; the user has to type it in the window themselves');
    if (el.disabled || el.readOnly) throw new Error('that field cannot be edited');
    if (n) {
      el.scrollIntoView({ block: 'center', behavior: 'instant' });
      const r = el.getBoundingClientRect();
      mark(r.left + Math.min(r.width / 2, 40), r.top + r.height / 2);
    }
    if (el.matches('select')) {
      const want = clean(text).toLowerCase();
      const options = [...el.options];
      const pick = options.find((o) => clean(o.text).toLowerCase() === want) ?? options.find((o) => clean(o.text).toLowerCase().includes(want));
      if (!pick) throw new Error(`no such option; there is: ${options.slice(0, 40).map((o) => clean(o.text)).join(', ')}`);
      el.value = pick.value;
      for (const type of ['input', 'change']) el.dispatchEvent(new Event(type, { bubbles: true }));
      return false;
    }
    if (!el.matches('input,textarea') && !el.isContentEditable) throw new Error('that does not take text');
    el.focus();
    if (keep) return true;
    if (el.select) el.select();
    else getSelection().selectAllChildren(el);
    return true;
  };

  const STYLES = ['display', 'position', 'width', 'height', 'margin', 'padding', 'border', 'color', 'background-color', 'background-image',
    'font', 'line-height', 'opacity', 'visibility', 'overflow', 'z-index', 'transform', 'flex', 'grid-template-columns', 'gap', 'box-shadow', 'border-radius', 'cursor'];
  const DULL = new Set(['none', 'normal', 'auto', 'static', 'visible', '0px', 'rgba(0, 0, 0, 0)', '1', '0 1 auto', '']);
  const element = (n) => {
    const el = find(n);
    const r = el.getBoundingClientRect();
    const css = getComputedStyle(el);
    const path = [];
    for (let p = el; p && path.length < 6; p = p.parentElement)
      path.unshift(p.tagName.toLowerCase() + (p.id ? `#${p.id}` : '') + [...p.classList].slice(0, 3).map((c) => `.${c}`).join(''));
    const copy = el.cloneNode(true);
    for (const field of [copy, ...copy.querySelectorAll('input')]) if (isSecret(field)) field.removeAttribute('value');
    return [`path: ${path.join(' > ')}`, `box: ${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)}`,
      ...STYLES.map((k) => [k, css.getPropertyValue(k)]).filter(([, v]) => !DULL.has(v)).map(([k, v]) => `${k}: ${v}`),
      '', copy.outerHTML].join('\n');
  };

  // Changes for as long as the page is still moving. What we added ourselves does not count.
  const pulse = () => `${document.readyState} ${document.querySelectorAll(':not([data-conjure])').length} ${document.body?.textContent.length}`;
  // For how many ms the page has looked the same. `again` starts counting from now.
  // It looks when asked and sets no timer, because a covered window's timers can run late.
  let seen, since;
  const quiet = (again) => {
    const now = pulse();
    if (again || now !== seen) [seen, since] = [now, performance.now()];
    return performance.now() - since;
  };
  return { read, locate, focus, element, quiet, done: () => bars('block') };
})()
