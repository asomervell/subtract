import { createWland } from '/vendor/wland/client.mjs';
import { loadApplicationControls } from '/application-controls.js';
import { createWorkspaceLayout } from '/workspace-layout.js';
import { bindAppearance } from '/workspace-appearance.js';
import { setDockIcon } from '/workspace-icons.js';
import { createWindowChrome, loadIntegratedHeaders } from '/window-chrome.js';

const desktop = document.getElementById('desktop');
const switcher = document.getElementById('window-switcher');
const status = document.getElementById('connection-status');
const themeMenu = document.getElementById('workspace-theme');
const openOverview = document.getElementById('open-overview');
const closeOverview = document.getElementById('close-overview');
const overview = document.getElementById('window-overview');
const overviewGrid = document.getElementById('overview-windows');
const emptyOverview = document.getElementById('overview-empty');
const layoutChoices = document.querySelectorAll('[data-layout-choice]');
const buttons = new Map();
const cards = new Map();
const captions = new WeakMap();
let desktopSession;
let applicationControls;
let integratedHeaders;
let layoutController;
let synced = false;
let lastDesktopFocus;

function readSetting(key, choices) {
  try {
    const saved = localStorage.getItem(`subtract.workspace.${key}`);
    if (choices.includes(saved)) return saved;
  } catch {
    // A browser policy can block storage without blocking the workspace.
  }
  return choices[0];
}

function writeSetting(key, value) {
  try {
    localStorage.setItem(`subtract.workspace.${key}`, value);
  } catch {
    // The setting stays in effect for this tab even without storage.
  }
}

let layout = readSetting('layout', ['floating', 'tiled']);
const appearance = bindAppearance(themeMenu, updateSwitcher);

function updateLayoutControls() {
  document.documentElement.dataset.layout = layout;
  for (const choice of layoutChoices) {
    choice.setAttribute('aria-pressed', String(choice.dataset.layoutChoice === layout));
  }
}

updateLayoutControls();
for (const choice of layoutChoices) {
  choice.addEventListener('click', () => {
    layout = choice.dataset.layoutChoice;
    writeSetting('layout', layout);
    updateLayoutControls();
    overview.close();
    layoutController?.schedule();
    const focused = lastDesktopFocus && windowByKey(lastDesktopFocus);
    if (focused && !focused.minimized) focused.raise();
  });
}

function setStatus(state, label) {
  status.dataset.sessionState = state;
  status.textContent = label;
  openOverview.disabled = state !== 'connected';
}

function windowByKey(key) {
  return desktopSession.windows().find((entry) => entry.key === key);
}

function focusWindow(key) {
  if (overview.open) overview.close();
  windowByKey(key)?.raise();
}

function capturePreview(canvas, window) {
  if (!window) return;
  const { conn, surface } = window;
  const source = desktopSession.view.canvas(conn, surface);
  if (!source?.width || !source.height || source.width * source.height > 8_388_608) return;
  const preview = canvas.getBoundingClientRect();
  const scaleFactor = devicePixelRatio || 1;
  canvas.width = Math.max(1, Math.round(preview.width * scaleFactor));
  canvas.height = Math.max(1, Math.round(preview.height * scaleFactor));

  let image = source;
  let flipped = false;
  if (!source.getContext('2d')) {
    const pixels = desktopSession.view.readPixels(conn, surface);
    if (!pixels?.data.length) return;
    image = document.createElement('canvas');
    image.width = pixels.width;
    image.height = pixels.height;
    const bytes = new Uint8ClampedArray(pixels.data.buffer, pixels.data.byteOffset, pixels.data.byteLength);
    image.getContext('2d').putImageData(new ImageData(bytes, pixels.width, pixels.height), 0, 0);
    flipped = true;
  }

  const context = canvas.getContext('2d');
  const scale = Math.min(canvas.width / image.width, canvas.height / image.height);
  const width = image.width * scale;
  const height = image.height * scale;
  const left = (canvas.width - width) / 2;
  const top = (canvas.height - height) / 2;
  context.save();
  context.clearRect(0, 0, canvas.width, canvas.height);
  context.translate(left, flipped ? top + height : top);
  if (flipped) context.scale(1, -1);
  context.drawImage(image, 0, 0, width, height);
  context.restore();
}

function createCard(key, window) {
  const article = document.createElement('article');
  article.className = 'overview-window';
  const preview = document.createElement('button');
  preview.type = 'button';
  preview.className = 'window-preview';
  const canvas = document.createElement('canvas');
  canvas.width = 540;
  canvas.height = 338;
  canvas.setAttribute('aria-hidden', 'true');
  requestAnimationFrame(() => {
    // Wland may have mapped the canvas before choosing its renderer or painting its first commit.
    if (overview.open && canvas.isConnected) capturePreview(canvas, window);
  });
  const label = document.createElement('span');
  preview.append(canvas, label);
  preview.addEventListener('click', () => focusWindow(key));

  const action = document.createElement('button');
  action.className = 'shell-button';
  action.type = 'button';
  action.addEventListener('click', () => {
    const entry = windowByKey(key);
    if (entry?.minimized) focusWindow(key);
    else entry?.minimize();
  });
  article.append(preview, action);
  overviewGrid.append(article);
  return { article, preview, label, action };
}

function updateOverview(windows, views) {
  const keys = new Set(windows.map(({ key }) => key));
  for (const [key, card] of cards) {
    if (!keys.has(key)) {
      card.article.remove();
      cards.delete(key);
    }
  }
  for (const window of windows) {
    let card = cards.get(window.key);
    if (!card) {
      card = createCard(window.key, views.get(window.key));
      cards.set(window.key, card);
    }
    const title = window.title || window.appId || 'Window';
    card.label.textContent = title;
    card.preview.setAttribute('aria-label', `Focus ${title}`);
    card.action.textContent = window.minimized ? 'Restore' : 'Minimize';
    card.action.setAttribute('aria-label', `${card.action.textContent} ${title}`);
  }
  emptyOverview.hidden = windows.length > 0;
}

function updateSwitcher() {
  const windows = desktopSession?.windows() ?? [];
  const views = new Map(desktopSession?.view.windows().map((window) => [window.key, window]));
  const keys = new Set(windows.map((window) => window.key));
  const focused = windows.find((window) => window.focused);
  if (focused) lastDesktopFocus = focused.key;
  else if (!keys.has(lastDesktopFocus)) lastDesktopFocus = undefined;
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
      button.className = 'dock-button';
      button.type = 'button';
      button.addEventListener('click', () => focusWindow(window.key));
      buttons.set(window.key, button);
      switcher.append(button);
    }
    const title = window.title || window.appId || 'Window';
    button.setAttribute('aria-label', title);
    button.setAttribute('aria-pressed', String(window.focused));
    button.title = title;
    button.toggleAttribute('data-minimized', window.minimized);
    setDockIcon(button, window, themeMenu.value, 'workspaceAssets' in document.documentElement.dataset);
    const view = views.get(window.key);
    if (view) updateWindowChrome(window, view, title);
  }
  if (desktopSession) applicationControls?.update(desktopSession.view, windows, views, themeMenu.value);
  switcher.hidden = windows.length === 0;
  if (overview.open) updateOverview(windows, views);
  layoutController?.schedule();
}

function updateWindowChrome(window, { conn, element, surface }, title) {
  const key = window.key;
  let update = captions.get(element);
  if (!update) {
    update = createWindowChrome(
      element,
      desktop,
      () => windowByKey(key),
      (left, top) => desktopSession.engine.setWindowPosition(conn, surface, left, top),
      () => layout === 'floating',
    );
    captions.set(element, update);
    element.setAttribute('role', 'group');
  }
  element.setAttribute('aria-label', title);
  update(window, title, integratedHeaders.has(window.appId));
}

function toggleOverview() {
  if (overview.open) overview.close();
  else if (!openOverview.disabled) {
    cards.clear();
    overviewGrid.replaceChildren();
    overview.showModal();
    updateSwitcher();
  }
}

openOverview.addEventListener('click', toggleOverview);
closeOverview.addEventListener('click', () => overview.close());
window.addEventListener('keydown', (event) => {
  const shortcut = event.code === 'KeyO' && event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
  if ((!shortcut || openOverview.disabled) && !(overview.open && event.key === 'Escape')) return;
  event.preventDefault();
  event.stopPropagation();
  if (!event.repeat) toggleOverview();
}, { capture: true });

function onSessionEvent(event) {
  applicationControls?.paint(event);
  if (event.type === 'synced') {
    synced = true;
    setStatus('connected', 'Connected');
    layoutController?.synced();
    appearance.synced();
    updateSwitcher();
  } else if (event.type === 'close') {
    if (overview.open) overview.close();
    layoutController?.pause();
    if (event.takenOver) setStatus('disconnected', 'Opened in another tab');
    else if (synced) setStatus('connecting', 'Reconnecting');
    else setStatus('disconnected', 'Disconnected');
    updateSwitcher();
  }
}

try {
  [applicationControls, integratedHeaders] = await Promise.all([
    loadApplicationControls(),
    loadIntegratedHeaders(),
  ]);
  desktopSession = await createWland({
    container: desktop,
    onWindowsChange: updateSwitcher,
    onEvent: onSessionEvent,
    decorations: 'server',
    interactive: () => layout === 'tiled',
  });
  layoutController = createWorkspaceLayout(desktopSession, desktop, switcher, () => layout);
  if (synced) layoutController.synced();
  updateSwitcher();
} catch (error) {
  console.error(error);
  setStatus('disconnected', 'Could not open workspace');
}
