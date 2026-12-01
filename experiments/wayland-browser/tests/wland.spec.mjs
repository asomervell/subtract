import { createHash } from 'node:crypto';
import { expect, test } from '@playwright/test';

const origin = process.env.SUBTRACT_WLAND_URL;
const sessionHeader = Buffer.from('0c0400000008000000', 'hex');

test.use({ channel: 'chrome', viewport: { width: 1440, height: 1000 }, deviceScaleFactor: 2 });

test('the Wland shell reconnects to the same editor and terminal', async ({ page }) => {
  test.skip(!origin, 'Set SUBTRACT_WLAND_URL to the Wland session container.');
  const sessions = [];
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('websocket', (socket) => {
    if (new URL(socket.url()).pathname !== '/ws') return;
    socket.on('framereceived', ({ payload }) => {
      if (Buffer.isBuffer(payload) && payload.length >= 17
          && payload.subarray(0, sessionHeader.length).equals(sessionHeader)) {
        sessions.push(payload.subarray(sessionHeader.length, 17).toString('hex'));
      }
    });
  });

  const connected = page.locator('[data-session-state="connected"]');
  const switcher = page.getByRole('navigation', { name: 'Windows' });
  const editorButton = switcher.getByRole('button', { name: 'Editor', exact: true });
  const terminalButton = switcher.getByRole('button', { name: 'Terminal', exact: true });
  const windows = page.locator('[data-wland-window]');
  const editor = page.getByRole('group', { name: 'Editor', exact: true });
  const canvas = editor.locator('canvas').first();
  const windowKeys = () => windows.evaluateAll((items) => items
    .map((item) => item.getAttribute('data-wland-window')).sort());

  const editorImage = async () => {
    const box = await canvas.boundingBox();
    expect(box).not.toBeNull();
    const capture = await page.screenshot({
      clip: { x: box.x + 72, y: box.y + 40, width: 500, height: 70 },
      animations: 'disabled',
    });
    return createHash('sha256').update(capture).digest('hex');
  };

  await page.goto(origin);
  await expect(connected).toBeVisible();
  await expect(windows).toHaveCount(2);
  await expect.poll(() => sessions.length).toBe(1);
  await terminalButton.click();
  await expect(terminalButton).toHaveAttribute('aria-pressed', 'true');
  await editorButton.click();
  await expect(editorButton).toHaveAttribute('aria-pressed', 'true');

  const keys = await windowKeys();
  const box = await canvas.boundingBox();
  expect(box).not.toBeNull();
  await page.mouse.click(box.x + 340, box.y + 63);
  await page.mouse.move(0, 0);
  const before = await editorImage();
  await page.keyboard.type('wland reload proof');
  await expect.poll(editorImage).not.toBe(before);
  const typed = await editorImage();

  await page.reload();
  await expect(connected).toBeVisible();
  await expect(windows).toHaveCount(2);
  await expect.poll(() => sessions.length).toBe(2);
  await expect.poll(windowKeys).toEqual(keys);
  expect(sessions[1]).toBe(sessions[0]);
  await editorButton.click();
  await expect(editorButton).toHaveAttribute('aria-pressed', 'true');
  await page.mouse.move(0, 0);
  await expect.poll(editorImage).toBe(typed);
  expect(errors).toEqual([]);
});
