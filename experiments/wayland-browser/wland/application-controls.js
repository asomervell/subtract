import { ROLE_TOPLEVEL } from '/vendor/wland/client.mjs';

const policyUrl = '/workspace-assets/window-controls.json';

function validRect(region) {
  return region && ['right', 'top', 'width', 'height'].every((edge) =>
    Number.isInteger(region[edge]) && region[edge] >= 0 && region[edge] <= 256) &&
    region.width > 0 && region.height > 0;
}

export async function loadApplicationControls() {
  try {
    const response = await fetch(policyUrl, { signal: AbortSignal.timeout(1500) });
    if (!response.ok) return;
    const entries = Object.entries(await response.json()).filter(([, regions]) =>
      Array.isArray(regions) && regions.length > 0 && regions.length <= 8 && regions.every(validRect));
    return createApplicationControls(new Map(entries));
  } catch {
    // The policy is optional. Windows remain interactive if it is unavailable.
  }
}

function createApplicationControls(policy) {
  const active = new Map();
  const canvas = document.createElement('canvas');
  canvas.width = 1;
  canvas.height = 1;
  const sample = canvas.getContext('2d', { willReadFrequently: true });
  const key = ({ conn, surface }) => `${conn}:${surface}`;

  function update(view, windows, views, theme) {
    const covered = new Set();
    for (const window of windows) {
      const regions = policy.get(window.appId);
      const mapped = views.get(window.key);
      if (!regions || !mapped || window.fullscreen) continue;
      const id = key(mapped);
      const root = view.canvas(mapped.conn, mapped.surface);
      const hit = view.hitTarget(mapped.conn, mapped.surface);
      if (!root?.parentElement || !hit) continue;
      covered.add(id);
      let entry = active.get(id);
      if (!entry || entry.root !== root) {
        entry?.remove();
        entry = createCovers(root, regions);
        active.set(id, entry);
      }
      entry.mount(mapped.element, hit);
      if (entry.theme !== theme) {
        entry.theme = theme;
        entry.nextSample = 0;
        entry.samples = 0;
      }
    }
    for (const [id, entry] of active) {
      if (covered.has(id)) continue;
      entry.remove();
      active.delete(id);
    }
  }

  function paint(event) {
    if (event.type !== 'commit' || event.role !== ROLE_TOPLEVEL) return;
    const entry = active.get(key(event));
    if (!entry) return;
    entry.position(event.geometry, event.logicalWidth, event.logicalHeight);
    const now = performance.now();
    if (!sample || entry.samples >= 8 || entry.nextSample > now) return;
    entry.nextSample = now + 175;
    entry.samples++;
    entry.sampleColor(sample, event);
  }

  return { update, paint };
}

function createCovers(root, regions) {
  const covers = regions.map(() => {
    const cover = document.createElement('div');
    cover.className = 'application-control-cover';
    cover.setAttribute('aria-hidden', 'true');
    return cover;
  });
  let geometry;
  let zIndex;
  return {
    root,
    samples: 0,
    nextSample: 0,
    theme: undefined,
    mount(element, hit) {
      if (!covers[0].isConnected || hit.nextElementSibling !== covers[0]) hit.after(...covers);
      if (!geometry) {
        this.position({
          x: -root.parentElement.offsetLeft,
          y: -root.parentElement.offsetTop,
          width: element.offsetWidth,
          height: element.offsetHeight,
        });
      }
    },
    position(box, width, height) {
      const next = box.width > 0 && box.height > 0 ? box : { x: 0, y: 0, width, height };
      if (!next.width || !next.height) return;
      if (geometry?.x === next.x && geometry.y === next.y &&
          geometry.width === next.width && geometry.height === next.height &&
          zIndex === root.style.zIndex) return;
      geometry = { ...next };
      zIndex = root.style.zIndex;
      regions.forEach(({ right, top, width, height }, index) => {
        const style = covers[index].style;
        style.left = `${next.x + Math.max(0, next.width - right - width)}px`;
        style.top = `${next.y + top}px`;
        style.width = `${width}px`;
        style.height = `${height}px`;
        style.zIndex = zIndex;
      });
    },
    sampleColor(context, event) {
      if (!geometry || !root.width || !root.height || !event.logicalWidth || !event.logicalHeight) return;
      // Read a single adjacent background pixel into a separate 2D canvas
      // while Wland's just-presented WebGL drawing buffer is still valid.
      const furthest = regions.reduce((max, { right, width }) => Math.max(max, right + width), 0);
      const x = (geometry.x + Math.max(0, geometry.width - furthest - 2)) * root.width / event.logicalWidth;
      const y = (geometry.y + regions[0].top + 2) * root.height / event.logicalHeight;
      context.clearRect(0, 0, 1, 1);
      context.drawImage(root, Math.floor(x), Math.floor(y), 1, 1, 0, 0, 1, 1);
      const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
      if (alpha < 245) return;
      const color = `rgb(${red} ${green} ${blue})`;
      for (const cover of covers) cover.style.backgroundColor = color;
      if ((this.theme === 'stone') === (red + green + blue < 384)) this.samples = 8;
    },
    remove() {
      for (const cover of covers) cover.remove();
    },
  };
}
