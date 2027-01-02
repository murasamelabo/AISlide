import { test, expect } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { openSample } from './fixtures';

test.beforeEach(async ({ page }) => {
  await openSample(page);
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
  await page.getByRole('button', { name: 'Generate with AI', exact: true }).click();
  await expect(page.getByText('local-fixture-model', { exact: true })).toBeVisible();
  await page.getByLabel('Slide count', { exact: true }).fill('3');
});

test('a model draft is reviewed before application and can be undone', async ({ page }) => {
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  await page.getByLabel('Source text', { exact: true }).fill('Synthetic fixture notes. Not factual data.');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await expect(page.locator('.generation-review')).toBeVisible();
  await expect(page.locator('.document-name strong')).toHaveText('Quarterly performance');
  await expect(page.getByText('AI content unverified', { exact: true })).toBeVisible();
  await page.screenshot({ path: '.artifacts/generation-desktop.png', fullPage: true });
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.locator('.document-name strong')).toHaveText('Fixture-generated analysis');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
});

test('a design preset and output language reach generation and the draft keeps its design', async ({ page }) => {
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op !== 'generate') return route.fallback();
    const response = await route.fetch();
    const draft = await response.json();
    draft.issues.push({ code: 'SECTION_ICONS_LEFT_OUT', severity: 'warning', message: 'report.sections[1].items: with icons the texts do not fit' });
    await route.fulfill({ response, json: draft });
  });
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  // The default design is chosen, and there is no draft without one.
  const design = page.getByLabel('Design', { exact: true });
  await expect(design).toHaveValue('trust');
  await expect(design.getByRole('option')).toHaveCount(7);
  await design.selectOption('minimal');
  await page.getByLabel('Output language', { exact: true }).selectOption('en');
  const sent = page.waitForRequest((request) => request.url().endsWith('/api/core') && request.postDataJSON()?.op === 'generate');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  const input = (await sent).postDataJSON().input;
  expect(input.design_preset).toBe('minimal');
  expect(input.language).toBe('en');
  await expect(page.locator('.generation-review')).toBeVisible();
  await expect(page.locator('.draft-preview')).toContainText('Fixture-generated analysis');
  // What the slides leave out is said before the draft is applied.
  await expect(page.locator('.generation-review .layout-issues').getByRole('listitem')).toHaveText([/report\.sections\[1\]\.items/]);
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.locator('.document-name strong')).toHaveText('Fixture-generated analysis');
});

test('a draft with the IDs of removed slides becomes a new presentation', async ({ page }) => {
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  await page.getByRole('button', { name: /^Slide 3:/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete slide', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(11);
  await page.getByRole('button', { name: 'Generate with AI', exact: true }).click();
  await page.getByLabel('Slide count', { exact: true }).fill('3');
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  const unsaved = page.getByRole('dialog', { name: 'Unsaved changes', exact: true });
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await unsaved.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Apply draft', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await unsaved.getByRole('button', { name: 'Discard changes', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.locator('.document-name strong')).toHaveText('Fixture-generated analysis');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
});

test('a longer draft than the one before becomes a new presentation, for its slides would have the IDs of removed ones', async ({ page }) => {
  const draft = async (slides: string) => {
    await page.getByLabel('Slide count', { exact: true }).fill(slides);
    await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
    await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
    await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  };
  await draft('3');
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  await page.getByRole('button', { name: 'Generate with AI', exact: true }).click();
  await draft('4');
  await page.getByRole('dialog', { name: 'Unsaved changes', exact: true }).getByRole('button', { name: 'Discard changes', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(4);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
});

test('a draft takes the place of the report and of a slide that was added to it, and can be undone', async ({ page }) => {
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  // The report stays with its slides, and the sections and items of the draft have IDs that it has too.
  await page.getByRole('button', { name: 'New slide', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(13);
  await page.getByRole('button', { name: 'Generate with AI', exact: true }).click();
  await page.getByLabel('Slide count', { exact: true }).fill('3');
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.getByRole('dialog', { name: 'Unsaved changes', exact: true })).toHaveCount(0);
  await expect(page.locator('.document-name strong')).toHaveText('Fixture-generated analysis');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(13);
});

test('a draft becomes a new presentation where the report did not make the slides', async ({ page }) => {
  await page.route('**/api/core', async (route) => {
    const { id, ...body } = route.request().postDataJSON();
    if (body.op !== 'compile') return route.fallback();
    const core = async (postData: object) => (await route.fetch({ postData })).json();
    const { deck, report, issues } = await core(body);
    deck.slides.forEach((slide: { id: string }, index: number) => { slide.id = `slide-${index + 1}`; });
    await route.fulfill({ json: { document: await core({ op: 'new_document', id, deck, report }), issues } });
  });
  await openSample(page);
  await page.unroute('**/api/core');
  await page.getByRole('button', { name: 'Generate with AI', exact: true }).click();
  await page.getByLabel('Slide count', { exact: true }).fill('3');
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(3);
  await expect(page.locator('.document-name strong')).toHaveText('Fixture-generated analysis');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
});

test('a diagram of a draft can be edited as one', async ({ page }) => {
  await page.route('**/api/core', async (route) => {
    const { op, id, input } = route.request().postDataJSON();
    if (op !== 'generate') return route.fallback();
    const steps = ['Collect', 'Sort', 'Choose'].map((label) => ({ label, detail: 'Synthetic step' }));
    const report = { title: 'Synthetic draft', subtitle: '', period: '2026', source: 'Synthetic data', sections: [{ title: 'The way', layout: 'diagram', part: { preset: 'vertical-flow/rail', data: { kind: 'rail_steps', steps } } }] };
    const response = await route.fetch({ postData: { op: 'compile', id, report, options: { design_preset: input.design_preset } } });
    await route.fulfill({ response });
  });
  await page.getByLabel('Slide count', { exact: true }).fill('1');
  await page.getByLabel('Brief', { exact: true }).fill('Prepare a concise data report');
  await page.getByLabel('Design', { exact: true }).selectOption('trust');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await page.getByRole('button', { name: 'Apply draft', exact: true }).click();
  await expect(page.locator('.document-name strong')).toHaveText('Synthetic draft');
  await page.getByRole('button', { name: 'Select s1-primary', exact: true }).click();
  await page.getByRole('button', { name: 'Edit part data', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Parts library', exact: true })).toBeVisible();
});

test('invalid model output preserves the existing presentation', async ({ page }) => {
  await page.getByLabel('Brief', { exact: true }).fill('FAIL_INVALID_JSON');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('model output is not valid');
  await expect(page.getByRole('button', { name: 'Apply draft', exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
  await expect(page.getByRole('button', { name: /^Slide \d+:/ })).toHaveCount(12);
});

test('cancel stops generation without changing the deck and permits a retry', async ({ page }) => {
  await page.getByLabel('Brief', { exact: true }).fill('WAIT_FOR_CANCELLATION');
  const pending = page.waitForRequest((request) => request.url().endsWith('/api/core') && request.postDataJSON()?.op === 'generate');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await pending;
  await page.getByRole('button', { name: 'Cancel generation', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Generate report', exact: true }).getByRole('status')).toContainText('Generation cancelled');
  await expect(page.locator('.document-name strong')).toHaveText('Quarterly performance');
  await page.getByLabel('Brief', { exact: true }).fill('Retry after cancellation');
  await page.getByRole('button', { name: 'Generate draft', exact: true }).click();
  await expect(page.locator('.generation-review')).toBeVisible();
});

test('generation dialog fits small screens and labels its controls', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const dialog = page.getByRole('dialog', { name: 'Generate report' });
  const bounds = await dialog.boundingBox();
  expect(bounds!.width).toBeLessThanOrEqual(390);
  const results = await new AxeBuilder({ page }).include('dialog').analyze();
  expect(results.violations.filter((issue) => ['critical', 'serious'].includes(issue.impact ?? ''))).toEqual([]);
  await page.screenshot({ path: '.artifacts/generation-mobile.png', fullPage: true });
});