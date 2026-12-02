import { EDGE_BOTTOM, EDGE_LEFT, EDGE_RIGHT, EDGE_TOP } from '/vendor/wland/client.mjs';

const margin = 16;
const gap = 12;
const storeKey = 'subtract.workspace.floating';

function loadFloating(id) {
  try {
    const saved = JSON.parse(sessionStorage.getItem(storeKey));
    if (saved?.id === id && Array.isArray(saved.windows)) return new Map(saved.windows);
  } catch {
    // The workspace also works with browser storage disabled.
  }
  return new Map();
}

function saveFloating(id, windows) {
  try {
    sessionStorage.setItem(storeKey, JSON.stringify({ id, windows: [...windows] }));
  } catch {
    // Keep the current geometry in memory when the browser cannot save it.
  }
}

function currentGeometry({ element }) {
  return [element.offsetLeft, element.offsetTop, element.offsetWidth, element.offsetHeight];
}

function gridCells(count, width, height, rowGap) {
  if (!count) return [];
  const columns = Math.min(Math.ceil(Math.sqrt(count)), Math.max(1, Math.floor(width / 320)));
  const rows = Math.ceil(count / columns);
  const cellWidth = Math.max(1, Math.floor((width - gap * (columns - 1)) / columns));
  const cellHeight = Math.max(1, Math.floor((height - rowGap * (rows - 1)) / rows));
  return Array.from({ length: count }, (_, index) => {
    const column = index % columns;
    const row = Math.floor(index / columns);
    const edges = (row === 0 ? EDGE_TOP : 0) | (row === rows - 1 ? EDGE_BOTTOM : 0) |
      (column === 0 ? EDGE_LEFT : 0) | (column === columns - 1 ? EDGE_RIGHT : 0);
    return [margin + column * (cellWidth + gap), margin + row * (cellHeight + rowGap), cellWidth, cellHeight, edges];
  });
}

export function createWorkspaceLayout(session, desktop, dock, currentLayout) {
  let id;
  let floating = new Map();
  let positioned = new Map();
  let queued = false;
  let ready = false;

  function place(window, [left, top, width, height, edges = 0]) {
    window.element.style.left = `${left}px`;
    window.element.style.top = `${top}px`;
    session.engine.setWindowPosition(window.conn, window.surface, left, top);
    session.engine.setTiled(window.conn, window.surface, edges, width, height);
  }

  function refresh() {
    const current = session.engine.session()?.id;
    if (!ready || !current) return;
    if (id !== current) {
      id = current;
      floating = loadFloating(id);
      positioned.clear();
    }
    const reserved = dock.offsetHeight ? dock.offsetHeight + 2 * margin : 0;
    const maxHeight = Math.max(1, desktop.clientHeight - reserved);
    session.engine.setBounds(desktop.clientWidth, maxHeight, desktop.clientWidth, maxHeight);
    const mapped = session.view.windows();
    const keys = new Set(mapped.map(({ key }) => key));
    let saved = false;
    for (const key of floating.keys()) {
      if (!keys.has(key)) saved = floating.delete(key) || saved;
    }
    const windows = mapped.filter((window) => window.element.offsetWidth > 0 || window.minimized);
    if (currentLayout() === 'floating') {
      if (floating.size === 0 && !saved) return;
      for (const window of windows) {
        if (window.maximized || window.fullscreen) continue;
        const geometry = floating.get(window.key);
        if (Array.isArray(geometry) && geometry.length === 4 && geometry.every(Number.isFinite)) {
          place(window, geometry);
        }
        floating.delete(window.key);
      }
      saveFloating(id, floating);
      positioned.clear();
      return;
    }

    const visible = windows.filter((window) => !window.minimized && !window.fullscreen && !window.maximized);
    for (const window of visible) {
      if (floating.has(window.key)) continue;
      floating.set(window.key, currentGeometry(window));
      saved = true;
    }
    if (saved) saveFloating(id, floating);
    const width = Math.max(1, desktop.clientWidth - 2 * margin);
    const height = Math.max(1, maxHeight - margin);
    const caption = Number.parseFloat(getComputedStyle(desktop).getPropertyValue('--caption-height'));
    const cells = gridCells(visible.length, width, height, gap + (caption || 0));
    const next = new Map();
    visible.forEach((window, index) => {
      const cell = cells[index];
      const target = cell.join(',');
      next.set(window.key, target);
      if (positioned.get(window.key) !== target) place(window, cell);
    });
    positioned = next;
  }

  function schedule() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      refresh();
    });
  }

  const observer = new ResizeObserver(schedule);
  observer.observe(desktop);
  observer.observe(dock);
  return {
    schedule,
    pause() { ready = false; },
    synced() {
      // A new viewer is sent new DOM surfaces and resets Wland's tile edges.
      ready = true;
      positioned.clear();
      schedule();
    },
  };
}
