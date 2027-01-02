import { test, expect } from '@playwright/test';
import { framedInHighContrast, openSample } from './fixtures';
import AxeBuilder from '@axe-core/playwright';
import sharp from 'sharp';
import type { PartCatalog } from '../../apps/studio/src/types';

for (const width of [1440, 390]) {
  test(`open list recommendations preserve legacy choices at ${width}px`, async ({ page }) => {
    test.setTimeout(120_000);
    await page.setViewportSize({ width, height: 1000 });
    await openSample(page);
    await page.getByRole('button', { name: 'Parts library', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
    for (const [category, name] of [['list', 'Open text rows'], ['list-horizontal', 'Open editorial columns'], ['list-enumeration', 'Open text grid']]) {
      await dialog.getByLabel('Part category', { exact: true }).selectOption(category);
      await expect(dialog.locator('.part-preset').first()).toHaveAttribute('aria-label', name);
      await expect(dialog.getByRole('button', { name, exact: true })).toHaveAttribute('aria-pressed', 'true');
      await expect(dialog.getByRole('button', { name: 'Insert part', exact: true })).toBeEnabled();
      await page.evaluate(() => document.fonts.ready);
      await expect(dialog.locator('.part-preview .slide-text')).toHaveCount(10);
      const overflow = await dialog.locator('.part-preview .slide-text').evaluateAll(nodes => nodes.filter(node => node.scrollHeight > node.clientHeight + 2 || node.scrollWidth > node.clientWidth + 2).map(node => node.textContent));
      expect(overflow, category).toEqual([]);
      const pixels = await dialog.locator('.part-preview').screenshot({ path: `.artifacts/open-list-design-20260926/studio-${category}-${width}.png` });
      expect((await sharp(pixels).removeAlpha().stats()).channels.some(channel => channel.stdev > 8)).toBe(true);
    }
    await dialog.getByLabel('Part category', { exact: true }).selectOption('list');
    await dialog.getByRole('button', { name: 'Accent rail', exact: true }).click();
    await dialog.getByLabel('Part title', { exact: true }).fill('Retained legacy list');
    await dialog.getByLabel('Part category', { exact: true }).selectOption('list-horizontal');
    await dialog.getByLabel('Part category', { exact: true }).selectOption('list');
    await expect(dialog.getByRole('button', { name: 'Accent rail', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await expect(dialog.getByLabel('Part title', { exact: true })).toHaveValue('Retained legacy list');
    await dialog.getByRole('button', { name: 'Insert part', exact: true }).click();
    await expect(dialog).toHaveCount(0);
    await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
    await expect(dialog.getByRole('button', { name: 'Accent rail', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await expect(dialog.getByLabel('Part title', { exact: true })).toHaveValue('Retained legacy list');
  });
}

test('specialized analysis presets stay listed without replacing category defaults', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  for (const [category, generic, specialized] of [
    ['vertical-bar-graph', 'Balanced columns', 'Pareto chart'], ['horizontal-bar-graph', 'Balanced bars', 'Bullet graphs'], ['line-graph', 'Trend overview', 'Control chart'],
    ['water-fall', 'Running bridge', 'Plan versus actual variance'], ['matrix', 'Check matrix', 'Risk matrix'], ['tree', 'Organization chart', 'Fishbone diagram'],
    ['correlation', 'Circular network', 'C4 container diagram'], ['flow', 'Step cards', 'Swimlane process'], ['list-horizontal', 'Open editorial columns', 'KPI cards'],
  ]) {
    await dialog.getByLabel('Part category', { exact: true }).selectOption(category);
    await expect(dialog.locator('.part-preset').first()).toHaveAttribute('aria-label', generic);
    await expect(dialog.getByRole('button', { name: generic, exact: true })).toHaveAttribute('aria-pressed', 'true');
    const names = await dialog.locator('.part-preset').evaluateAll(nodes => nodes.map(node => node.getAttribute('aria-label')));
    expect(names.indexOf(specialized), category).toBeGreaterThan(names.indexOf(generic));
  }
});

test('editorial fact values stay text and incompatible presets get their matching data', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('list-horizontal');
  await dialog.getByRole('button', { name: 'Open fact columns', exact: true }).click();
  const value = dialog.getByLabel('items 1 value', { exact: true });
  await expect(value).toHaveAttribute('type', 'text');
  await value.fill('85%');
  await dialog.getByLabel('Part title', { exact: true }).fill('Retained editorial title');
  await expect(dialog.getByRole('button', { name: 'Insert part', exact: true })).toBeEnabled();
  await dialog.getByRole('tab', { name: 'JSON', exact: true }).click();
  const metadata = dialog.getByLabel('Part metadata JSON', { exact: true });
  expect(JSON.parse(await metadata.inputValue()).items[0].value).toBe('85%');
  await dialog.getByRole('button', { name: 'Open icon columns', exact: true }).click();
  expect(JSON.parse(await metadata.inputValue()).kind).toBe('icon_columns');
  await expect(dialog.getByLabel('Part title', { exact: true })).toHaveValue('Retained editorial title');
  await dialog.getByRole('tab', { name: 'Data', exact: true }).click();
  await expect(dialog.getByRole('button', { name: 'Insert part', exact: true })).toBeEnabled();
  await expect(dialog.getByRole('alert')).toHaveCount(0);
});

test('code keeps its lines when it is changed in the fields of a part', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('list');
  await dialog.getByRole('button', { name: 'Code or terminal text', exact: true }).click();
  const code = dialog.getByLabel('code', { exact: true });
  const example = await code.inputValue();
  expect(example.length).toBeGreaterThan(120);
  expect(example.split('\n').length).toBeGreaterThan(5);
  // The longest detail of a part fits in the fields of one line.
  await expect(dialog.getByLabel('caption', { exact: true })).toHaveAttribute('maxlength', '240');
  // As somebody types it: a letter at the end of the last line, and one more line.
  await code.press('Control+End');
  await code.pressSequentially('!\nend');
  await expect(code).toHaveValue(`${example}!\nend`);
  await dialog.getByRole('button', { name: 'Insert part', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
  await expect(code).toHaveValue(`${example}!\nend`);
});

test('an entry that is added to a list of the deck gets an ID of its own', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('list');
  await dialog.getByRole('button', { name: 'Numbered agenda', exact: true }).click();
  await dialog.getByRole('button', { name: 'Insert part', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const metadata = async () => {
    await dialog.getByRole('tab', { name: 'JSON', exact: true }).click();
    return JSON.parse(await dialog.getByLabel('Part metadata JSON', { exact: true }).inputValue()).items as { id?: string; label: string }[];
  };
  await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
  await expect(dialog.getByLabel('items 1 label', { exact: true })).toBeVisible();
  await expect(dialog.getByLabel('items 1 id', { exact: true })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Add items', exact: true }).click();
  await dialog.getByLabel('items 5 label', { exact: true }).fill('One more');
  const given = await metadata();
  expect(given.slice(0, 4).every(({ id }) => id)).toBe(true);
  expect(given[4].id).toBeUndefined();
  await dialog.getByRole('button', { name: 'Update part', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
  await expect(dialog.getByLabel('items 5 label', { exact: true })).toHaveValue('One more');
  const kept = await metadata();
  expect(kept.slice(0, 4)).toEqual(given.slice(0, 4));
  expect(kept[4].id).toMatch(/^i\d+$/);
  expect(new Set(kept.map(({ id }) => id)).size).toBe(5);
});

test('parts library inserts, updates and reopens editable metadata from one PPTX', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('vertical-bar-graph');
  await dialog.getByRole('button', { name: 'Balanced columns', exact: true }).click();
  await dialog.getByLabel('Part title', { exact: true }).fill('Quarterly part');
  await dialog.getByRole('button', { name: 'Insert part', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('.slide-stage').getByText('Quarterly part', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
  await dialog.getByLabel('Part title', { exact: true }).fill('Revised part');
  await dialog.getByRole('button', { name: 'Update part', exact: true }).click();
  await expect(page.locator('.slide-stage').getByText('Revised part', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.locator('.slide-stage').getByText('Quarterly part', { exact: true })).toBeVisible();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Save PPTX', exact: true }).click();
  const file = await download;
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles((await file.path())!);
  await expect(page.getByRole('button', { name: /^Select part-/ })).toHaveCount(1);
  await page.getByRole('button', { name: /^Select part-/ }).click();
  await expect(page.getByRole('button', { name: 'Edit part data', exact: true })).toBeEnabled();
});

for (const width of [1440,390]) {
  test(`parts library fits and is labeled at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await openSample(page);
    await page.getByRole('button', { name: 'Parts library', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
    await dialog.getByLabel('Part category', { exact: true }).selectOption('map');
    await dialog.getByRole('button', { name: 'Global locations', exact: true }).click();
    await expect(dialog.locator('.part-preview svg').first()).toBeVisible();
    await expect(dialog.locator('.part-preset.active')).toHaveCSS('border-left-color', 'rgb(0, 23, 193)');
    await expect(dialog.locator('.part-preset.active strong')).toHaveCSS('font-size', '16px');
    const insets = await dialog.locator('.part-preset').evaluateAll((nodes) => nodes.map((node) => getComputedStyle(node).padding));
    expect([...new Set(insets)]).toEqual([width === 390 ? '12px' : '16px']);
    expect(await framedInHighContrast(page, dialog.locator('.part-preset'))).toEqual(['Global locations']);
    await page.evaluate(() => document.fonts.ready);
    expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
    const results = await new AxeBuilder({page}).include('.parts-panel').analyze();
    expect(results.violations.filter((issue) => ['serious','critical'].includes(issue.impact ?? ''))).toEqual([]);
    await dialog.screenshot({ path: `.artifacts/parts-library-${width}.png` });
  });
}

test('all catalog part previews render with visible content and fitted labels', async ({ page }) => {
  test.setTimeout(240_000);
  await page.setViewportSize({ width: 1500, height: 1000 });
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  const catalog = await page.evaluate(async () => (await fetch('/api/core', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ op: 'part_catalog' }) })).json()) as PartCatalog;
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Parts library', exact: true });
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  for (const preset of catalog.presets) {
    await dialog.getByLabel('Part category', { exact: true }).selectOption(preset.category);
    await dialog.getByRole('button', { name: preset.name, exact: true }).click();
    await expect(dialog.getByRole('button', { name: 'Insert part', exact: true })).toBeEnabled();
    await expect(dialog.locator('.part-preview [role="status"]')).toHaveCount(0);
    await page.evaluate(() => document.fonts.ready);
    // The lines have to stand in their frame. The letters of some fonts are higher than a line and reach over it, which the page shows as PowerPoint does.
    const overflow = await dialog.locator('.part-preview .slide-text').evaluateAll((nodes) => nodes.filter((node) => getComputedStyle(node).overflow !== 'visible' || node.scrollWidth > node.clientWidth + 2
      || [...node.children].some((line) => line.getBoundingClientRect().bottom > node.getBoundingClientRect().bottom + 2)).map((node) => node.textContent));
    expect(overflow, preset.id).toEqual([]);
    const pixels = await dialog.locator('.part-preview').screenshot({ path: `.artifacts/parts-previews/${preset.id.replaceAll('/', '-')}.png` });
    const stats = await sharp(pixels).removeAlpha().stats();
    expect(stats.channels.some((channel) => channel.stdev > 8), preset.id).toBe(true);
  }
  expect(errors).toEqual([]);
});

test('radial connectors have a visible SVG viewport', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog=page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('radiation');
  await expect(dialog.getByRole('button', { name: 'Insert part', exact: true })).toBeEnabled();
  const extents=await dialog.locator('.part-preview svg.connector-line').evaluateAll((nodes)=>nodes.map((node)=>[Number(node.getAttribute('width')),Number(node.getAttribute('height'))]));
  expect(extents).toHaveLength(4);
  expect(extents.every(([width,height])=>width>=1 && height>=1)).toBe(true);
});

test('part drafts survive category browsing and JSON to fields switching', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Parts library', exact: true }).click();
  const dialog=page.getByRole('dialog', { name: 'Parts library', exact: true });
  await dialog.getByLabel('Part category', { exact: true }).selectOption('vertical-bar-graph');
  await dialog.getByLabel('Part title', { exact: true }).fill('My retained draft');
  await dialog.getByRole('tab', { name: 'JSON', exact: true }).click();
  const input=dialog.getByLabel('Part metadata JSON', { exact: true });
  const data=JSON.parse(await input.inputValue()); data.categories[0]='Edited in JSON';
  await input.fill(JSON.stringify(data));
  await dialog.getByRole('tab', { name: 'JSON', exact: true }).click();
  await expect(input).toHaveValue(JSON.stringify(data));
  await dialog.locator('.part-preset').nth(1).click();
  await expect(input).toHaveValue(JSON.stringify(data));
  await dialog.getByRole('tab', { name: 'Data', exact: true }).click();
  await expect(dialog.getByLabel('categories 1', { exact: true })).toHaveValue('Edited in JSON');
  await dialog.getByLabel('Part category', { exact: true }).selectOption('map');
  await dialog.getByLabel('Part category', { exact: true }).selectOption('vertical-bar-graph');
  await expect(dialog.getByLabel('Part title', { exact: true })).toHaveValue('My retained draft');
  await expect(dialog.getByLabel('categories 1', { exact: true })).toHaveValue('Edited in JSON');
  await dialog.getByRole('tab', { name: 'JSON', exact: true }).click();
  await input.fill('{invalid');
  await dialog.getByRole('tab', { name: 'Data', exact: true }).click();
  await expect(input).toBeVisible();
  await expect(dialog.getByRole('alert')).toBeVisible();
});