import { test, expect } from '@playwright/test';
import { openSample, openWithoutDesign } from './fixtures';
import AxeBuilder from '@axe-core/playwright';

test('edit, undo and export a real twelve-slide deck', async ({ page }) => {
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  await page.getByRole('button', { name: 'Select s1-title', exact: true }).click();
  await page.getByLabel('Text content', { exact: true }).fill('Edited quarterly report');
  await page.getByRole('button', { name: 'Apply changes' }).click();
  await expect(page.locator('.slide-stage').getByText('Edited quarterly report', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.locator('.slide-stage').getByText('Edited quarterly report', { exact: true })).toHaveCount(0);
  const pending = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Save PPTX', exact: true }).click();
  const download = await pending;
  expect(download.suggestedFilename()).toBe('sample-report.pptx');
  await download.saveAs('.artifacts/report.pptx');
  await expect(page.getByText(/^PPTX export completed \/ The file has the report data\./)).toBeVisible();
  await page.screenshot({ path: '.artifacts/studio-desktop.png', fullPage: true });
});

test('invalid report does not discard the open deck', async ({ page }) => {
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  await page.getByRole('button', { name: 'Report data', exact: true }).click();
  await page.getByLabel('Report JSON', { exact: true }).fill('{"title": "incomplete"}');
  await page.getByRole('button', { name: 'Compile report', exact: true }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
});

test('changed report data makes the slide of its section anew, and one undo brings the others back', async ({ page }) => {
  await openSample(page);
  const slides = page.getByRole('button', { name: /^Slide \d+:/ });
  await expect(slides).toHaveCount(12);
  await page.getByRole('button', { name: 'Report data', exact: true }).click();
  const field = page.getByLabel('Report JSON', { exact: true });
  const report = JSON.parse(await field.inputValue());
  report.sections[0].title = 'Changed in the report';
  report.sections.pop();
  await field.fill(JSON.stringify(report));
  const compile = page.getByRole('button', { name: 'Compile report', exact: true });
  await expect(compile).toHaveAccessibleDescription('Compiling the report makes the slides of changed sections anew. Changes made on them stay where the report says the same as before, and are replaced elsewhere. Other slides stay. Undo brings the changes back unless they take more than 4 MiB, as several photos can.');
  await compile.click();
  await expect(slides).toHaveCount(11);
  await expect(page.locator('.slide-stage').getByText('Changed in the report', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(slides).toHaveCount(12);
  await expect(page.locator('.slide-stage').getByText('Changed in the report', { exact: true })).toHaveCount(0);
});

test('the report of an opened file can be changed', async ({ page }) => {
  await openSample(page);
  const headers = { Origin: new URL(page.url()).origin };
  const core = async (data: object) => (await page.request.post('/api/core', { headers, data })).json();
  const { deck, report, parts } = await core({ op: 'compile', report: await core({ op: 'sample' }), options: { design_preset: 'trust' } });
  const document = await core({ op: 'new_document', id: 'saved', deck, report, parts: parts ?? [] });
  const { base64 } = await core({ op: 'export_presentation', document });
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles({ name: 'saved.pptx', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', buffer: Buffer.from(base64, 'base64') });
  await expect(page.locator('.document-name')).toContainText('saved.pptx');
  await page.getByRole('button', { name: 'Report data', exact: true }).click();
  const field = page.getByLabel('Report JSON', { exact: true });
  const changed = JSON.parse(await field.inputValue());
  changed.sections[0].title = 'Changed in the report';
  await field.fill(JSON.stringify(changed));
  await page.getByRole('button', { name: 'Compile report', exact: true }).click();
  await expect(page.locator('.slide-stage').getByText('Changed in the report', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
});

test('a report from before the designs keeps its slides until a design is chosen', async ({ page }) => {
  await openWithoutDesign(page);
  const stage = page.locator('.slide-stage');
  await expect(stage.getByText('Workshop plan', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Report data', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Report data', exact: true });
  const [field, compile, design] = [dialog.getByLabel('Report JSON', { exact: true }), dialog.getByRole('button', { name: 'Compile report', exact: true }), dialog.getByLabel('Design', { exact: true })];
  await expect(design).toHaveCount(0);
  const report = JSON.parse(await field.inputValue());
  report.sections[0].title = 'Changed in the report';
  await field.fill(JSON.stringify(report));
  await compile.click();
  await expect(dialog.getByRole('alert')).toContainText('its slides keep their look. To change words, close this window and edit them on the slide.');
  await expect(design).toHaveValue('');
  await expect(design.getByRole('option')).toHaveCount(8);
  await expect(stage.getByText('Workshop plan', { exact: true })).toHaveCount(1);
  await design.selectOption('minimal');
  await dialog.screenshot({ path: '.artifacts/report-without-design.png' });
  await compile.click();
  await expect(dialog.getByRole('status', { name: 'Report notes', exact: true })).toContainText('No words by hand were found there');
  await expect(design).toHaveCount(0);
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  await expect(stage.getByText('Changed in the report', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(stage.getByText('Workshop plan', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(4);
});

test('what the slides do not show of a report is said beside it', async ({ page }) => {
  await openSample(page);
  await page.getByRole('button', { name: 'Report data', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Report data', exact: true });
  const [field, compile, notes] = [dialog.getByLabel('Report JSON', { exact: true }), dialog.getByRole('button', { name: 'Compile report', exact: true }), dialog.getByRole('status', { name: 'Report notes', exact: true })];
  const report = JSON.parse(await field.inputValue());
  report.sections[1].title = 'Changed in the report';
  report.sections[1].metrics = [{ label: 'Orders', value: '120' }];
  await field.fill(JSON.stringify(report));
  await compile.click();
  await expect(notes).toContainText('report.sections[1].metrics is not on the slide');
  await expect(notes.getByRole('listitem')).toHaveCount(1);
  await expect(page.getByRole('button', { name: /^Slide 2: Changed in the report/, includeHidden: true })).toHaveCount(1);
  await expect(field, 'the field has the report as it is kept, with the ID of what was new').toHaveValue(/"id": "i\d+",\s+"label": "Orders"/);
  await dialog.screenshot({ path: '.artifacts/report-notes.png' });
  delete report.sections[1].metrics;
  await field.fill(JSON.stringify(report));
  await compile.click();
  await expect(dialog).toHaveCount(0);
});

test('small viewport remains usable and has no horizontal overflow', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: '.artifacts/studio-mobile.png', fullPage: true });
});

test('editor controls have no serious automated accessibility violations', async ({ page }) => {
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  const notes = page.locator('#workspace-notes');
  await expect(notes).toHaveAttribute('tabindex', '0');
  await expect(notes).toHaveAccessibleName('Slide notes and messages');
  await page.getByRole('separator', { name: 'Notes height', exact: true }).focus();
  await page.keyboard.press('Tab');
  await expect(notes).toBeFocused();
  const results = await new AxeBuilder({ page }).exclude('.slide-surface').analyze();
  expect(results.violations.filter((violation) => ['serious', 'critical'].includes(violation.impact ?? ''))).toEqual([]);
});

test('a standard PPTX restores its own title', async ({ page }) => {
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  const headers = { Origin: new URL(page.url()).origin };
  const response = await page.request.post('/api/core', { headers, data: { op: 'sample' } });
  const report = await response.json();
  const compiled = await page.request.post('/api/core', { headers, data: { op: 'compile', report } });
  const { deck } = await compiled.json();
  deck.title = 'Restored native presentation';
  const exported = await page.request.post('/api/core', { headers, data: { op: 'export', deck } });
  const { base64 } = await exported.json();
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles({ name: 'saved.pptx', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', buffer: Buffer.from(base64, 'base64') });
  await expect(page.locator('.document-name strong')).toHaveText('Restored native presentation');
});