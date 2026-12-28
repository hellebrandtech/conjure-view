// The small bar that appears at the top while the mouse is over the window, and the corners
// that resize it. It runs in its own world, so the page cannot press these buttons.
(() => {
  if (globalThis.nextPress) return; // back on a page the browser had kept
  let press;
  globalThis.nextPress = () => new Promise((resolve) => (press = resolve));
  const host = document.createElement('div');
  host.dataset.conjure = '';
  host.style.cssText =
    'all:initial;display:block;position:fixed;inset:0;z-index:2147483647;pointer-events:none';
  const bar = document.createElement('div');
  bar.style.cssText =
    'position:absolute;top:3%;left:50%;transform:translateX(-50%);opacity:0;pointer-events:none;transition:opacity .15s;' +
    'display:flex;gap:2px;padding:4px;border-radius:99px;background:rgba(20,20,22,.85);' +
    'color:#fff;font:14px/24px "Segoe UI Symbol",sans-serif;user-select:none;cursor:default;white-space:nowrap';
  // Always there, unlike the bar: over a PDF the page only hears of the mouse once.
  const corners = [
    ['nw', 'top:0;left:0', 'nwse'],
    ['ne', 'top:0;right:0', 'nesw'],
    ['sw', 'bottom:0;left:0', 'nesw'],
    ['se', 'bottom:0;right:0', 'nwse'],
  ].map(([action, place, cursor]) => {
    const corner = document.createElement('div');
    corner.style.cssText = `position:absolute;${place};width:18px;height:18px;pointer-events:auto;cursor:${cursor}-resize`;
    corner.addEventListener('mousedown', (event) => event.isTrusted && event.button === 0 && press(action));
    return corner;
  });
  const buttons = [
    ['drag', '\u2725', 'Drag'],
    // For the shapes that have no corners to take hold of.
    ['se', '\u2921', 'Drag to resize'],
    ['picture', '\u{1F4F7}\uFE0E', 'Copy and save a picture of everything in this window'],
    ['mute', '\u266A', 'Mute or unmute'],
    ['close', '\u2715', 'Close'],
  ].map(([action, icon, label]) => {
    const button = document.createElement('div');
    button.textContent = icon;
    button.title = label;
    const held = { drag: 'move', se: 'nwse-resize' }[action];
    button.style.cssText = 'width:32px;text-align:center;cursor:' + (held ?? 'pointer');
    button.addEventListener(held ? 'mousedown' : 'click', (event) => {
      if (!event.isTrusted) return;
      if (action !== 'picture') return press(action);
      // Out of the picture first.
      host.style.display = 'none';
      requestAnimationFrame(() => requestAnimationFrame(() => press(action)));
    });
    return button;
  });
  bar.append(...buttons);
  host.attachShadow({ mode: 'closed' }).append(bar, ...corners);

  // Called by the app once the picture is taken.
  globalThis.pictureTaken = (worked) => {
    bar.textContent = worked ? 'Copied, and saved in Pictures \u203A conjure' : 'That did not work';
    bar.style.padding = '4px 16px';
    host.style.display = 'block';
    reveal();
    setTimeout(() => {
      bar.style.padding = '4px';
      bar.replaceChildren(...buttons);
    }, 1800);
  };

  let timer;
  const reveal = () => {
    if (!host.isConnected) document.documentElement.append(host);
    bar.style.opacity = 1;
    bar.style.pointerEvents = 'auto';
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (bar.matches(':hover')) return reveal();
      bar.style.opacity = 0;
      bar.style.pointerEvents = 'none';
    }, 1500);
  };
  // mouseover as well: over an iframe (a PDF) it is the only event this page gets.
  // Not while a button is down: the bar would come between a press and its release, and the
  // page would never get the click.
  for (const type of ['mousemove', 'mouseover']) window.addEventListener(type, (event) => event.buttons || reveal(), true);
})();
