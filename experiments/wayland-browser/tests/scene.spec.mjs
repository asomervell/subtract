import { createHash } from 'node:crypto';
import { expect, test } from '@playwright/test';

const origin = process.env.SUBTRACT_SCENE_URL;

test.use({ channel: 'chrome', deviceScaleFactor: 2, viewport: { width: 1440, height: 1000 } });

test('the remote editor draws locally beside picture-backed windows', async ({ page }) => {
  test.skip(!origin, 'Set SUBTRACT_SCENE_URL to the scene-only container.');
  const updates = [];
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('websocket', (socket) => {
    socket.on('framereceived', ({ payload }) => {
      if (typeof payload === 'string') updates.push(JSON.parse(payload));
    });
  });
  await page.goto(origin);

  const editor = page.locator('[data-window-id]').filter({
    has: page.locator('.window-title').and(page.getByText('Editor', { exact: true })),
  });
  const canvas = editor.locator('canvas[data-surface-id]');
  await expect(canvas).toBeVisible();
  await expect(page.locator('img[data-popup="false"]')).toHaveCount(2);
  const id = Number(await editor.getAttribute('data-window-id'));
  const latestScene = () => updates.findLast((update) => update.type === 'scene' && update.id === id);
  const text = () => latestScene()?.commands.filter((command) => command.op === 'text')
    .map((command) => command.text).join('\n') ?? '';
  const digest = async () => createHash('sha256').update(await canvas.evaluate((node) => node.toDataURL())).digest('hex');

  await expect.poll(text).toContain('Workspace notes');
  expect(await canvas.evaluate((node) => node.width)).toBe(latestScene().width * 2);
  await editor.locator('.window-titlebar').click();
  await canvas.click({ position: { x: 340, y: 34 } });
  const beforeEdit = await digest();
  await page.keyboard.type('qzx');
  await expect.poll(text).toContain('qzx');
  await expect.poll(digest).not.toBe(beforeEdit);

  const beforeScroll = await digest();
  await page.mouse.wheel(0, 370);
  await expect.poll(text).not.toContain('Workspace notes');
  await expect.poll(digest).not.toBe(beforeScroll);
  expect(updates.some((update) => update.type === 'frame' && update.id === id)).toBe(false);

  updates.length = 0;
  await page.reload();
  await expect(canvas).toBeVisible();
  await expect.poll(text).not.toContain('Workspace notes');
  await editor.locator('.window-titlebar').click();
  await canvas.hover({ position: { x: 340, y: 34 } });
  await page.mouse.wheel(0, -420);
  await expect.poll(text).toContain('qzx');

  const resizedBytes = await page.evaluate((windowId) => new Promise((resolve, reject) => {
    const url = new URL('/session?scenes=1', location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const socket = new WebSocket(url);
    const timer = setTimeout(() => {
      socket.close();
      reject(new Error('No complete scene after editor resize'));
    }, 5000);
    socket.addEventListener('message', ({ data }) => {
      const update = JSON.parse(data);
      if (update.type === 'state' && update.windows.some((window) => window.id === windowId)) {
        socket.send(JSON.stringify({ type: 'resize', id: windowId, width: 1216, height: 736 }));
      }
      if (update.type === 'scene' && update.id === windowId && update.width === 1216 && update.height === 736) {
        clearTimeout(timer);
        socket.close();
        resolve(new TextEncoder().encode(data).length);
      }
    });
  }), id);
  expect(resizedBytes).toBeGreaterThan(4096);
  expect(errors).toEqual([]);
});
