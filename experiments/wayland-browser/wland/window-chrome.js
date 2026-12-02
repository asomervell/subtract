export async function loadIntegratedHeaders() {
  try {
    const response = await fetch('/workspace-assets/integrated-headers.json', {
      signal: AbortSignal.timeout(1500),
    });
    if (response.ok) {
      const apps = Object.entries(await response.json());
      return new Set(apps.filter(([, enabled]) => enabled === true).map(([id]) => id));
    }
  } catch {
    // A legacy image can use ordinary shell captions without a policy asset.
  }
  return new Set();
}

const actions = [
  ['close', 'Close', (window) => window.close()],
  ['minimize', 'Minimize', (window) => window.minimize()],
  ['zoom', 'Zoom', (window) => {
    window.raise();
    window.setMaximized(!window.maximized);
  }],
];

export function createWindowChrome(element, desktop, getEntry, moveWindow, canMove) {
  const caption = document.createElement('div');
  caption.className = 'window-caption';
  const controls = document.createElement('div');
  controls.className = 'window-controls';
  controls.setAttribute('role', 'group');
  controls.setAttribute('aria-label', 'Window controls');
  const title = document.createElement('span');
  title.className = 'window-caption-title';
  title.setAttribute('aria-hidden', 'true');

  let zoom;
  for (const [id, label, action] of actions) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'window-control';
    button.dataset.windowAction = id;
    button.setAttribute('aria-label', label);
    button.title = label;
    button.addEventListener('click', () => {
      const entry = getEntry();
      if (entry) action(entry);
    });
    controls.append(button);
    if (id === 'zoom') zoom = button;
  }
  caption.append(controls, title);
  element.append(caption);

  let drag;
  caption.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || controls.contains(event.target)) return;
    const entry = getEntry();
    if (!entry) return;
    event.preventDefault();
    entry.raise();
    if (!canMove() || entry.maximized || entry.fullscreen) return;
    drag = {
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      left: element.offsetLeft,
      top: element.offsetTop,
    };
    caption.setPointerCapture(event.pointerId);
  });
  caption.addEventListener('pointermove', (event) => {
    if (drag?.pointer !== event.pointerId) return;
    const maxLeft = Math.max(0, desktop.clientWidth - controls.offsetWidth - 16);
    const maxTop = Math.max(0, desktop.clientHeight - 32);
    const left = Math.min(maxLeft, Math.max(0, drag.left + event.clientX - drag.x));
    const top = Math.min(maxTop, Math.max(0, drag.top + event.clientY - drag.y));
    element.style.left = `${left}px`;
    element.style.top = `${top}px`;
    moveWindow(left, top);
  });
  caption.addEventListener('lostpointercapture', () => { drag = undefined; });
  caption.addEventListener('dblclick', (event) => {
    if (controls.contains(event.target)) return;
    const entry = getEntry();
    if (entry) entry.setMaximized(!entry.maximized);
  });

  return (window, label, integrated) => {
    title.textContent = integrated ? '' : label;
    title.hidden = integrated;
    element.toggleAttribute('data-integrated-header', integrated);
    element.dataset.windowAppId = window.appId;
    element.toggleAttribute('data-window-focused', window.focused);
    element.toggleAttribute('data-window-zoomed', window.maximized);
    const zoomLabel = window.maximized ? 'Restore size' : 'Zoom';
    zoom.setAttribute('aria-label', zoomLabel);
    zoom.title = zoomLabel;
  };
}
