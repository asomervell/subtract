import { expect, test } from '@playwright/test';

const origin = process.env.SUBTRACT_WLAND_WORKSPACE_URL;

test.use({ channel: 'chrome', viewport: { width: 1440, height: 1000 }, deviceScaleFactor: 2 });

test('the Wland workspace can focus, arrange, and restore live windows', async ({ page }) => {
  test.skip(!origin, 'Set SUBTRACT_WLAND_WORKSPACE_URL to a dedicated Wland session container.');
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));

  const connected = page.locator('[data-session-state="connected"]');
  const appearance = page.getByRole('combobox', { name: 'Appearance' });
  const switcher = page.getByRole('navigation', { name: 'Windows' });
  const editorButton = switcher.getByRole('button', { name: 'Editor', exact: true });
  const terminalButton = switcher.getByRole('button', { name: 'Terminal', exact: true });
  const editor = page.locator('[data-wland-window][aria-label="Editor"]');
  const terminal = page.locator('[data-wland-window][aria-label="Terminal"]');
  const overview = page.getByRole('dialog', { name: 'Windows' });
  const openOverview = page.getByRole('button', { name: 'Overview', exact: true });
  const html = page.locator('html');

  const sideBySide = async () => {
    const boxes = await Promise.all([editor.boundingBox(), terminal.boundingBox()]);
    if (boxes.some((box) => !box)) return false;
    const [left, right] = boxes.sort((first, second) => first.x - second.x);
    return Math.abs(left.y - right.y) < 2 && left.x + left.width <= right.x + 1;
  };

  await page.goto(origin);
  await expect(connected).toBeVisible();
  await expect(editor).toBeVisible();
  await expect(terminal).toBeVisible();
  const original = await editor.boundingBox();
  expect(original).not.toBeNull();

  await appearance.selectOption('stone');
  await expect(html).toHaveAttribute('data-theme', 'stone');
  await editorButton.click();
  await page.keyboard.press('Alt+o');
  await expect(overview).toBeVisible();
  const editorPreview = overview.getByRole('button', { name: 'Focus Editor' });
  await expect(editorPreview).toBeVisible();
  await expect(overview.getByRole('button', { name: 'Focus Terminal' })).toBeVisible();
  await expect.poll(() => editorPreview.locator('canvas').evaluate((canvas) => {
    const sample = canvas.getContext('2d').getImageData(canvas.width / 2, canvas.height / 2, 1, 1);
    return sample.data[3] > 0;
  })).toBe(true);

  await overview.getByRole('button', { name: 'Minimize Editor' }).click();
  await expect(editor).toBeHidden();
  await overview.getByRole('button', { name: 'Restore Editor' }).click();
  await expect(overview).toBeHidden();
  await expect(editor).toBeVisible();
  await expect(editorButton).toHaveAttribute('aria-pressed', 'true');

  await openOverview.click();
  await overview.getByRole('button', { name: 'Focus Terminal' }).click();
  await expect(overview).toBeHidden();
  await expect(terminalButton).toHaveAttribute('aria-pressed', 'true');

  await openOverview.click();
  await overview.getByRole('button', { name: 'Tile', exact: true }).click();
  await expect(html).toHaveAttribute('data-layout', 'tiled');
  await expect.poll(sideBySide).toBe(true);
  await expect(terminalButton).toHaveAttribute('aria-pressed', 'true');
  const tile = await editor.boundingBox();
  await page.mouse.move(tile.x + 120, tile.y + 60);
  await page.keyboard.down('Alt');
  await page.mouse.down();
  await page.mouse.move(tile.x + 175, tile.y + 90, { steps: 3 });
  await page.mouse.up();
  await page.keyboard.up('Alt');
  await expect.poll(() => editor.boundingBox()).toEqual(tile);

  const windowKey = await editor.getAttribute('data-wland-window');
  await page.reload();
  await expect(connected).toBeVisible();
  await expect(appearance).toHaveValue('stone');
  await expect(html).toHaveAttribute('data-layout', 'tiled');
  await expect(editor).toHaveAttribute('data-wland-window', windowKey);
  await expect.poll(sideBySide).toBe(true);

  await openOverview.click();
  await overview.getByRole('button', { name: 'Float', exact: true }).click();
  await expect(html).toHaveAttribute('data-layout', 'floating');
  await expect.poll(() => editor.boundingBox()).toEqual(original);
  await openOverview.click();
  await page.keyboard.press('Escape');
  await expect(overview).toBeHidden();
  expect(errors).toEqual([]);
});
