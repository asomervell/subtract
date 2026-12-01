import { execFileSync } from 'node:child_process';
import { expect, test } from '@playwright/test';

const origin = process.env.SUBTRACT_NATIVE_WORKSPACE_URL;
const container = process.env.SUBTRACT_NATIVE_WORKSPACE_CONTAINER;

test.use({ channel: 'chrome', viewport: { width: 1440, height: 1040 } });

test('Editor and Terminal stay in the same Smithay workspace after reconnect', async ({ page }) => {
  test.skip(!origin || !container, 'Set the Smithay workspace URL and container name.');
  const readFile = (name) => {
    try {
      return execFileSync('docker', ['exec', container, 'cat', `/workspace/${name}`], {
        encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
      });
    } catch {
      return null;
    }
  };
  const updates = [];
  page.on('websocket', (socket) => {
    socket.on('framereceived', ({ payload }) => {
      if (typeof payload === 'string') updates.push(JSON.parse(payload));
    });
  });
  const connected = page.locator('#connection-status[data-state="connected"]');
  const windowByTitle = (title) => page.locator('[data-window-id]').filter({
    has: page.locator('.window-title').and(page.getByText(title, { exact: true })),
  });
  const editor = windowByTitle('Editor');
  const terminal = windowByTitle('Terminal');
  const canvas = editor.locator('canvas');

  await page.goto(origin);
  await expect(connected).toBeAttached();
  await expect(canvas).toBeVisible();
  await expect(terminal.locator('img[data-surface-id]')).toBeVisible();
  const editorId = Number(await editor.getAttribute('data-window-id'));
  const terminalId = await terminal.getAttribute('data-window-id');
  const editorText = () => updates.findLast(({ type, id }) => type === 'scene' && id === editorId)
    ?.commands.filter(({ op }) => op === 'text').map(({ text }) => text).join('\n') ?? '';

  await editor.locator('.window-titlebar').click();
  await canvas.click({ position: { x: 340, y: 34 } });
  const marker = `qzx${Date.now().toString(36)}`;
  await page.keyboard.type(marker);
  await expect.poll(editorText).toContain(marker);

  await page.getByRole('navigation', { name: 'Windows' })
    .getByRole('button', { name: 'Terminal', exact: true }).click();
  await terminal.locator('img[data-surface-id]').click({ position: { x: 70, y: 90 } });
  const terminalFile = `terminal-${marker}`;
  await page.keyboard.type(`touch ${terminalFile}`);
  await page.keyboard.press('Enter');
  await expect.poll(() => readFile(terminalFile)).toBe('');
  await expect.poll(() => readFile('notes.md')).toContain(marker);

  updates.length = 0;
  await page.reload();
  await expect(connected).toBeAttached();
  await expect(editor).toHaveAttribute('data-window-id', String(editorId));
  await expect(terminal).toHaveAttribute('data-window-id', terminalId);
  await expect.poll(editorText).toContain(marker);
});
