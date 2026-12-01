import { createWland } from '/vendor/wland/client.mjs';

const desktop = document.getElementById('desktop');
const switcher = document.getElementById('window-switcher');
const status = document.getElementById('connection-status');
const buttons = new Map();
let desktopSession;
let synced = false;

function setStatus(state, label) {
  status.dataset.sessionState = state;
  status.textContent = label;
}

function updateSwitcher() {
  const windows = desktopSession?.windows() ?? [];
  const elements = new Map(desktopSession?.view.windows().map(({ key, element }) => [key, element]));
  const keys = new Set(windows.map((window) => window.key));
  for (const [key, button] of buttons) {
    if (!keys.has(key)) {
      button.remove();
      buttons.delete(key);
    }
  }
  for (const window of windows) {
    let button = buttons.get(window.key);
    if (!button) {
      button = document.createElement('button');
      button.type = 'button';
      button.addEventListener('click', () => {
        desktopSession.windows().find((entry) => entry.key === window.key)?.raise();
      });
      buttons.set(window.key, button);
      switcher.append(button);
    }
    const title = window.title || window.appId || 'Window';
    button.textContent = title;
    button.setAttribute('aria-pressed', String(window.focused));
    const element = elements.get(window.key);
    element?.setAttribute('role', 'group');
    element?.setAttribute('aria-label', title);
  }
  switcher.hidden = windows.length === 0;
}

function onSessionEvent(event) {
  if (event.type === 'synced') {
    synced = true;
    setStatus('connected', 'Connected');
    updateSwitcher();
  } else if (event.type === 'close') {
    if (event.takenOver) setStatus('disconnected', 'Opened in another tab');
    else if (synced) setStatus('connecting', 'Reconnecting');
    else setStatus('disconnected', 'Disconnected');
    updateSwitcher();
  }
}

try {
  desktopSession = await createWland({
    container: desktop,
    onWindowsChange: updateSwitcher,
    onEvent: onSessionEvent,
  });
  updateSwitcher();
} catch (error) {
  console.error(error);
  setStatus('disconnected', 'Could not open workspace');
}
