import { createHash } from 'node:crypto';
import { expect, test } from '@playwright/test';

const origin = process.env.SUBTRACT_WAYLAND_URL ?? 'http://127.0.0.1:8787';
const browserTarget = process.env.SUBTRACT_WAYLAND_BROWSER ?? 'chrome';
const windowSelector = '[data-window-id]';
const mainSelector = '[data-surface-id][data-popup="false"]';
const popupSelector = '[data-surface-id][data-popup="true"]';

test.use({
  browserName: browserTarget === 'webkit' ? 'webkit' : 'chromium',
  channel: browserTarget === 'chrome' ? 'chrome' : undefined,
  viewport: { width: 1440, height: 960 },
});

function windowByTitle(page, title) {
  return page.locator(windowSelector).filter({
    has: page.locator('.window-title').and(page.getByText(title, { exact: true })),
  });
}

async function imageDigest(locator) {
  await expect(locator).toBeVisible();
  const png = await locator.evaluate(async (image) => {
    await image.decode();
    return image.naturalWidth > 0 && image.naturalHeight > 0 ? image.src : '';
  });
  expect(png).toMatch(/^data:image\/png;base64,/);
  return createHash('sha256').update(png).digest('hex');
}

async function position(locator) {
  const box = await locator.boundingBox();
  expect(box).not.toBeNull();
  return { x: box.x, y: box.y };
}

async function dragTo(page, window, destination) {
  const titlebar = window.locator('.window-titlebar');
  const before = await position(window);
  const grab = await titlebar.evaluate((header) => {
    const bounds = header.getBoundingClientRect();
    const y = bounds.top + bounds.height / 2;
    for (const fraction of [0.5, 0.2, 0.8]) {
      const x = bounds.left + bounds.width * fraction;
      if (header.contains(document.elementFromPoint(x, y))) return { x, y };
    }
    return null;
  });
  expect(grab).not.toBeNull();
  await page.mouse.move(grab.x, grab.y);
  await page.mouse.down();
  await page.mouse.move(
    grab.x + destination.x - before.x,
    grab.y + destination.y - before.y,
    { steps: 10 },
  );
  await page.mouse.up();
}

test('two Wayland windows, popup input and session recovery', async ({ page, browser }) => {
  test.setTimeout(45_000);
  const pageErrors = [];
  page.on('pageerror', (error) => pageErrors.push(error.message));
  await page.goto(origin);

  const connected = page.locator('#connection-status[data-state="connected"]');
  const notes = windowByTitle(page, 'Notes');
  const reference = windowByTitle(page, 'Reference');
  const notesFrame = notes.locator(mainSelector);
  const referenceFrame = reference.locator(mainSelector);
  const popup = notes.locator(popupSelector);

  await expect(connected).toBeAttached();
  await expect(page.locator(windowSelector)).toHaveCount(2);
  const initialNotes = await imageDigest(notesFrame);
  const initialReference = await imageDigest(referenceFrame);
  expect(initialNotes).not.toBe(initialReference);

  const referenceBeforeMove = await position(reference);
  await dragTo(page, notes, { x: 60, y: 420 });
  const notesPosition = await position(notes);
  expect(notesPosition.x).toBeCloseTo(60, 0);
  expect(notesPosition.y).toBeCloseTo(420, 0);
  expect(await position(reference)).toEqual(referenceBeforeMove);

  await dragTo(page, reference, { x: 800, y: 120 });
  const referencePosition = await position(reference);
  expect(referencePosition.x).toBeCloseTo(800, 0);
  expect(referencePosition.y).toBeCloseTo(120, 0);
  expect(await position(notes)).toEqual(notesPosition);

  await notesFrame.click({ position: { x: 286, y: 40 } });
  await imageDigest(popup);
  if (process.env.SUBTRACT_WAYLAND_POPUP_SCREENSHOT) {
    await page.screenshot({ path: process.env.SUBTRACT_WAYLAND_POPUP_SCREENSHOT });
  }
  const notesWithPopup = await imageDigest(notesFrame);
  await popup.click({ position: { x: 78, y: 27 } });
  await expect(popup).toHaveCount(0);
  await expect.poll(() => imageDigest(notesFrame)).not.toBe(notesWithPopup);
  const updatedNotes = await imageDigest(notesFrame);
  expect(updatedNotes).not.toBe(initialNotes);
  expect(await imageDigest(referenceFrame)).toBe(initialReference);

  await notesFrame.click({ position: { x: 286, y: 40 } });
  await expect(popup).toBeVisible();
  await page.mouse.click(600, 600);
  await expect(popup).toHaveCount(0);
  expect(await imageDigest(notesFrame)).toBe(updatedNotes);

  await referenceFrame.click({ position: { x: 90, y: 167 } });
  await expect.poll(() => imageDigest(referenceFrame)).not.toBe(initialReference);
  const updatedReference = await imageDigest(referenceFrame);
  expect(await imageDigest(notesFrame)).toBe(updatedNotes);

  await page.reload();
  await expect(connected).toBeAttached();
  await expect(page.locator(windowSelector)).toHaveCount(2);
  expect(await imageDigest(notesFrame)).toBe(updatedNotes);
  expect(await imageDigest(referenceFrame)).toBe(updatedReference);
  expect(await position(notes)).toEqual(notesPosition);
  expect(await position(reference)).toEqual(referencePosition);
  await expect(popup).toHaveCount(0);

  await reference.locator('.window-titlebar').click();
  await page.keyboard.press('Space');
  await expect.poll(() => imageDigest(referenceFrame)).not.toBe(updatedReference);
  expect(await imageDigest(notesFrame)).toBe(updatedNotes);
  expect(pageErrors).toEqual([]);
  if (process.env.SUBTRACT_WAYLAND_SCREENSHOT) {
    await page.screenshot({ path: process.env.SUBTRACT_WAYLAND_SCREENSHOT });
  }
  console.log(`Verified ${browser.browserType().name()} ${browser.version()} on ${process.platform} ${process.arch}`);
});
