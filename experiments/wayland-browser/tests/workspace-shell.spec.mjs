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

test('the Wland window caption controls the remote application', async ({ page }) => {
  test.skip(!origin, 'Set SUBTRACT_WLAND_WORKSPACE_URL to a dedicated Wland session container.');
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto(origin);
  await expect(page.locator('[data-session-state="connected"]')).toBeVisible();
  await expect(page.getByRole('combobox', { name: 'Appearance' })).toHaveValue('stone');

  const editor = page.getByRole('group', { name: 'Editor', exact: true });
  const terminal = page.getByRole('group', { name: 'Terminal', exact: true });
  const dock = page.getByRole('navigation', { name: 'Windows' });
  const editorIcon = dock.getByRole('button', { name: 'Editor', exact: true });
  const terminalIcon = dock.getByRole('button', { name: 'Terminal', exact: true });
  await expect(editorIcon).toHaveAttribute('data-app-icon', 'editor');
  await expect(terminalIcon).toHaveAttribute('data-app-icon', 'terminal');
  await editorIcon.click();
  await expect(editor.getByRole('group', { name: 'Window controls' })).toBeVisible();

  const before = await editor.boundingBox();
  const title = await editor.locator('.window-caption-title').boundingBox();
  await page.mouse.move(title.x + title.width / 2, title.y + title.height / 2);
  await page.mouse.down();
  await page.mouse.move(title.x + title.width / 2 + 35, title.y + title.height / 2 + 20, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => {
    const drag = await editor.boundingBox();
    return [drag.x - before.x, drag.y - before.y];
  }).toEqual([35, 20]);
  const floating = await editor.boundingBox();
  await page.reload();
  await expect(editor).toBeVisible();
  await expect.poll(() => editor.boundingBox()).toEqual(floating);
  await editorIcon.click();

  await editor.getByRole('button', { name: 'Zoom', exact: true }).click();
  await expect(editor.getByRole('button', { name: 'Restore size', exact: true })).toBeVisible();
  await expect.poll(async () => Math.round((await editor.boundingBox()).width)).toBeGreaterThan(floating.width);
  await editor.getByRole('button', { name: 'Restore size', exact: true }).click();
  await expect.poll(() => editor.boundingBox()).toEqual(floating);

  await editor.getByRole('button', { name: 'Minimize', exact: true }).click();
  await expect(editor).toBeHidden();
  await expect(editorIcon).toHaveAttribute('data-minimized', '');
  await editorIcon.click();
  await expect(editor).toBeVisible();
  await expect(editorIcon).toHaveAttribute('aria-pressed', 'true');
  await expect(terminal).toBeVisible();

  // Close is a Wayland request, so a successful close removes the app's surface.
  await editor.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(editor).toHaveCount(0);
  await expect(editorIcon).toHaveCount(0);
  await expect(terminal).toBeVisible();
});

test('the COSMIC workspace themes remote app pixels and loads application icons', async ({ page }) => {
  const cosmicOrigin = process.env.SUBTRACT_COSMIC_WORKSPACE_URL;
  test.skip(!cosmicOrigin, 'Set SUBTRACT_COSMIC_WORKSPACE_URL to a dedicated COSMIC apps container.');
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto(cosmicOrigin);
  await expect(page.locator('[data-session-state="connected"]')).toBeVisible();

  const dock = page.getByRole('navigation', { name: 'Windows' });
  const appearance = page.getByRole('combobox', { name: 'Appearance' });
  const apps = [
    [/COSMIC Text Editor/, 'editor'],
    [/COSMIC Files/, 'files'],
    [/COSMIC Terminal/, 'terminal'],
    [/^Grok Bot$/, 'grok'],
    [/^Oh My Pi$/, 'oh-my-pi'],
  ];
  for (const [name, kind] of apps) {
    const button = dock.getByRole('button', { name });
    await expect(button).toHaveAttribute('data-app-icon', kind);
    const icon = button.locator('img');
    await expect.poll(async () => icon.evaluate((image) => image.complete && image.naturalWidth > 0)).toBe(true);
  }

  const editorIcon = dock.getByRole('button', { name: /COSMIC Text Editor/ });
  const editor = page.getByRole('group', { name: /COSMIC Text Editor/ });
  const grokIcon = dock.getByRole('button', { name: 'Grok Bot', exact: true });
  const grok = page.getByRole('group', { name: 'Grok Bot', exact: true });
  const averageContentColor = async (window) => {
    const capture = await window.locator('canvas').first().screenshot();
    return page.evaluate(async (png) => {
      const image = new Image();
      image.src = `data:image/png;base64,${png}`;
      await image.decode();
      const canvas = document.createElement('canvas');
      canvas.width = 1;
      canvas.height = 1;
      const context = canvas.getContext('2d');
      const { width, height } = image;
      context.drawImage(image, width * 0.1, height * 0.13, width * 0.8, height * 0.74, 0, 0, 1, 1);
      const [red, green, blue] = context.getImageData(0, 0, 1, 1).data;
      return (red + green + blue) / 3;
    }, capture.toString('base64'));
  };
  const editorColor = () => averageContentColor(editor);
  const grokColor = () => averageContentColor(grok);

  await expect(appearance).toHaveValue('paper');
  await editorIcon.click();
  await expect.poll(editorColor).toBeGreaterThan(180);
  await grokIcon.click();
  await expect.poll(grokColor).toBeGreaterThan(180);
  await appearance.selectOption('stone');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'stone');
  await expect.poll(grokColor, { timeout: 15_000 }).toBeLessThan(95);
  await editorIcon.click();
  await expect.poll(editorColor, { timeout: 20_000 }).toBeLessThan(95);
  await expect(editorIcon.locator('img')).toHaveAttribute('src', /\/dark\//);

  const windowKey = await editor.getAttribute('data-wland-window');
  const grokKey = await grok.getAttribute('data-wland-window');
  await page.reload();
  await expect(appearance).toHaveValue('stone');
  await expect(editor).toHaveAttribute('data-wland-window', windowKey);
  await expect(grok).toHaveAttribute('data-wland-window', grokKey);
  await editorIcon.click();
  await expect.poll(editorColor).toBeLessThan(95);
  await grokIcon.click();
  await expect.poll(grokColor).toBeLessThan(95);
  expect(errors).toEqual([]);
});
