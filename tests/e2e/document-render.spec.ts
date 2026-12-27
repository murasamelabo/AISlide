import { test, expect, type Page } from '@playwright/test';
import type { Element, ChartKind, RichParagraph } from '../../packages/client/types';
import sharp from 'sharp';

const bounds = { id: 'content', x: 80, y: 80, width: 800, height: 480 };
const text: Extract<Element, { type: 'text' }> = { ...bounds, type: 'text', text: 'Heading\nSecond', font_size: 24, color: '202525', bold: false };

// With `edited` the document comes from the core, which takes edits of no other one.
async function render(page: Page, elements: Element[], edited = false) {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op !== 'create_presentation') return route.continue();
    const deck = { version: 1, title: 'Synthetic renderer fixture', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Renderer', notes: '', background: 'FFFFFF', elements }] };
    if (edited) return route.fulfill({ response: await route.fetch({ postData: { op: 'new_document', id: 'render-fixture', deck } }) });
    await route.fulfill({ json: { version: 1, id: 'render-fixture', revision: 0, hash: 'synthetic', sources: [], bindings: [], parts: [], deck } });
  });
  await page.goto('/');
  await expect(page.locator('.slide-stage [data-element-id]').first()).toBeVisible();
  await page.evaluate(async () => { await document.fonts.ready; });
  return errors;
}

test('rich paragraphs retain runs, units, numbering, language and explicit false styles', async ({ page }) => {
  await render(page, [{ ...text, bold: true, format: { paragraphs: [
    { alignment: 'right', margin_left: 190500, indent: -95250, line_spacing: { kind: 'points', value: 2250 }, space_before: { kind: 'percent', value: 50000 }, runs: [{ text: 'Heading', style: { bold: false, italic: true, underline: true, highlight: 'FFFF00', baseline: 30000, language: 'ja-JP', font_family: 'Noto Sans JP', font_size: 30, color: 'CC0000' } }] },
    { bullet: 'numbered', numbering: 'romanUcPeriod', number_start: 4, level: 1, runs: [{ text: 'Second' }] },
  ] } }]);
  const paragraph = page.locator('.slide-stage .document-paragraph').first();
  await expect(paragraph).toHaveCSS('text-align', 'right');
  await expect(paragraph).toHaveCSS('margin-left', '20px');
  await expect(paragraph).toHaveCSS('text-indent', '-10px');
  await expect(paragraph).toHaveCSS('line-height', '30px');
  const run = paragraph.locator('[lang="ja-JP"]');
  await expect(run).toHaveCSS('font-weight', '400');
  await expect(run).toHaveCSS('background-color', 'rgb(255, 255, 0)');
  await expect(run).toHaveCSS('vertical-align', '9px');
  await expect(page.locator('.slide-stage .document-list-marker')).toHaveText('IV.');
  const numbered = page.locator('.slide-stage .document-paragraph').nth(1);
  await expect(numbered).toHaveCSS('margin-left', '72px');
  await expect(numbered).toHaveCSS('text-indent', '-36px');
});

// A key figure with its change and its plan below it is one text: small lines take the room of small text, as in the core and in PowerPoint.
test('a line is as high as the largest words of its paragraph, whatever the size of the frame', async ({ page }) => {
  const paragraphs: RichParagraph[] = [
    { runs: [{ text: '12.4' }, { text: ' B', style: { font_size: 18 } }] },
    { space_before: { kind: 'percent', value: 50000 }, runs: [{ text: '+8.2%', style: { font_size: 16 } }] },
    { line_spacing: { kind: 'points', value: 900 }, runs: [{ text: 'Plan', style: { font_size: 20 } }] },
    { runs: [{ text: '' }] },
    { runs: [{ text: 'Large', style: { font_size: 80 } }, { text: ' and usual' }] },
  ];
  await render(page, [{ ...text, font_size: 44, text: paragraphs.map((paragraph) => paragraph.runs.map((run) => run.text).join('')).join('\n'), format: { paragraphs } }]);
  const shown = page.locator('.slide-stage .document-paragraph');
  expect(await shown.evaluateAll((nodes) => nodes.map((node) => (node as HTMLElement).offsetHeight))).toEqual([51, 18, 20, 51, 92]);
  await expect(shown.nth(1)).toHaveCSS('margin-top', '8px');
  await expect(shown.nth(4).locator('span').nth(1)).toHaveCSS('font-size', '44px');
});

// Where each line of a part of a paragraph starts, in pixels of the text box. The browser gives the space at the end of a line a rectangle of its own.
const lines = (part: HTMLElement | SVGElement) => {
  const box = part.closest('.document-paragraph')!.parentElement!;
  const place = box.getBoundingClientRect();
  const scale = place.width / box.offsetWidth;
  const starts = new Map<number, number>();
  for (const { top, left } of part.getClientRects()) {
    const line = Math.round((top - place.top) / scale);
    starts.set(line, Math.min(starts.get(line) ?? Infinity, (left - place.left) / scale));
  }
  return [...starts].map(([top, left]) => ({ top, left }));
};

// The bullet and what stands between the tabs of a paragraph, each with the lines that its runs take, in pixels of the text box.
const pieces = (paragraph: HTMLElement | SVGElement) => {
  const box = paragraph.parentElement!;
  const place = box.getBoundingClientRect();
  const scale = place.width / box.offsetWidth;
  const found: { top: number; left: number; right: number }[][] = [[]];
  const texts = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const parent = texts.currentNode.parentElement!;
    if (parent.matches('.document-tab')) { found.push([]); continue; }
    const range = document.createRange();
    range.selectNodeContents(texts.currentNode);
    const lines = new Map<number, { top: number; left: number; right: number }>();
    for (const rectangle of range.getClientRects()) {
      const [top, left, right] = [(rectangle.top - place.top) / scale, (rectangle.left - place.left) / scale, (rectangle.right - place.left) / scale];
      const line = lines.get(Math.round(top));
      lines.set(Math.round(top), { top, left: Math.min(left, line?.left ?? left), right: Math.max(right, line?.right ?? right) });
    }
    found.at(-1)!.push(...lines.values());
    if (parent.matches('.document-list-marker')) found.push([]);
  }
  return found;
};

test('list lines start below their text, and numbers and bullets follow the rules of the core', async ({ page }) => {
  const long = 'A first point that is long enough to need a second and a third line in this narrow text element';
  const paragraphs: RichParagraph[] = [
    { runs: [{ text: 'Heading' }] },
    { bullet: 'numbered', runs: [{ text: long }] },
    { bullet: 'numbered', runs: [{ text: '' }] },
    { bullet: 'numbered', runs: [{ text: 'Second', style: { font_size: 16, color: 'CC0000', bold: true, underline: true, highlight: 'FFFF00' } }] },
    { bullet: 'bullet', level: 1, runs: [{ text: long }] },
    { bullet: 'bullet', runs: [{ text: '' }] },
    { bullet: 'numbered', number_start: 9, runs: [{ text: long }] },
    { bullet: 'numbered', number_start: 9, runs: [{ text: long }] },
    { margin_left: 285750, indent: -285750, runs: [{ text: `1.\t${long}` }] },
    { bullet: 'bullet', bullet_color: '0066CC', runs: [{ text: 'Label\tValue' }] },
  ];
  await render(page, [{ ...text, width: 360, text: paragraphs.map((paragraph) => paragraph.runs.map((run) => run.text).join('')).join('\n'), format: { paragraphs } }]);
  const markers = page.locator('.slide-stage .document-list-marker');
  await expect(markers).toHaveText(['1.', '2.', '\u2022', '9.', '10.', '\u2022']);
  // The number looks like the text behind it, but is neither underlined nor highlighted.
  await expect(markers.nth(1)).toHaveCSS('font-size', '16px');
  await expect(markers.nth(1)).toHaveCSS('font-weight', '700');
  await expect(markers.nth(1)).toHaveCSS('color', 'rgb(204, 0, 0)');
  await expect(markers.nth(1)).toHaveCSS('text-decoration-line', 'none');
  await expect(markers.nth(1)).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  // A color of its own is that of the bullet alone.
  await expect(markers.nth(5)).toHaveCSS('color', 'rgb(0, 102, 204)');
  await expect(page.locator('.slide-stage .document-paragraph').nth(9).locator('.document-tabs')).not.toHaveCSS('color', 'rgb(0, 102, 204)');
  const paragraph = (index: number) => page.locator('.slide-stage .document-paragraph').nth(index);
  for (const [index, margin, start] of [[1, 36, 0], [4, 60, 43.2], [6, 36, 0], [7, 36, 0]]) {
    const [bullet] = await paragraph(index).locator('.document-list-marker').evaluate(lines);
    const places = await paragraph(index).locator('span').nth(1).evaluate(lines);
    expect(bullet.left).toBeCloseTo(start, 0);
    expect(places.length).toBeGreaterThan(1);
    for (const line of places) expect(Math.abs(line.left - margin)).toBeLessThan(0.6);
  }
  // A number that was typed, with a tab behind it, hangs in the same way.
  const [number, item] = await paragraph(8).evaluate(pieces);
  expect(number.map((line) => Math.round(line.left))).toEqual([0]);
  expect(item.length).toBeGreaterThan(1);
  for (const line of item) expect(Math.abs(line.left - 30)).toBeLessThan(0.6);
  // Text with tabs stays on the line of its bullet.
  const [marker, label, value] = await paragraph(9).evaluate(pieces);
  expect([marker[0].left, label[0].left, value[0].left].map(Math.round)).toEqual([7, 24, 96]);
  const tops = [marker, label, value].map((lines) => lines[0].top);
  expect(Math.max(...tops) - Math.min(...tops)).toBeLessThan(12);
});

// Where a tab ends depends on the words in front of it, and those are as wide as the browser draws them.
test('text behind a tab starts at the next stop that the words in front of it leave free', async ({ page }) => {
  const stop = (place: number, alignment?: 'center' | 'right' | 'decimal') => ({ position: place * 9525, alignment });
  const hanging = { margin_left: 228600, indent: -228600 };
  const long = 'and a value that is long enough to need a second line in this text element, which is as wide as many words';
  const paragraphs: RichParagraph[] = [
    { ...hanging, runs: [{ text: '1\tShort' }] },
    // The margin is a stop for the line that hangs out of it. These words end behind it.
    { ...hanging, runs: [{ text: 'Name:\tValue' }] },
    { tabs: [stop(60), stop(400)], runs: [{ text: 'A longer name\tValue' }] },
    { runs: [{ text: 'A\t\tB' }] },
    { tabs: [stop(400, 'right')], runs: [{ text: 'Right\t1,200' }] },
    { tabs: [stop(400, 'center')], runs: [{ text: 'Center\tMiddle' }] },
    { tabs: [stop(400, 'decimal')], runs: [{ text: 'Decimal\t1,234' }, { text: '.56', style: { bold: true } }] },
    { alignment: 'right', runs: [{ text: 'A\tB' }] },
    { margin_left: 228600, runs: [{ text: `Long\t${long}` }] },
    // No stop is left on the line.
    { tabs: [stop(900)], runs: [{ text: 'Beyond\tNext line' }] },
  ];
  await render(page, [{ ...text, text: paragraphs.map((paragraph) => paragraph.runs.map((run) => run.text).join('')).join('\n'), format: { paragraphs } }]);
  const shown = page.locator('.slide-stage .document-paragraph');
  await expect(shown).toHaveCount(paragraphs.length);
  const [short, name, longer, two, right, center, decimal, moved, wrapped, beyond] = await Promise.all(paragraphs.map((_, index) => shown.nth(index).evaluate(pieces)));
  const near = (value: number, place: number) => expect(Math.abs(value - place)).toBeLessThan(0.6);
  near(short[1][0].left, 24);
  near(name[1][0].left, 96);
  near(longer[1][0].left, 400);
  near(two[2][0].left, 192);
  near(right[1][0].right, 400);
  near((center[1][0].left + center[1][0].right) / 2, 400);
  near(decimal[1][0].right, 400);
  near(decimal[1][1].left, 400);
  // A line is laid out from its left end and moved as a whole.
  near(moved[1][0].left - moved[0][0].left, 96);
  near(moved[1][0].right, 800);
  near(wrapped[1][0].left, 96);
  expect(wrapped[1].length).toBeGreaterThan(1);
  for (const line of wrapped[1].slice(1)) near(line.left, 24);
  near(beyond[1][0].left, 0);
  expect(beyond[1][0].top).toBeGreaterThan(beyond[0][0].top + 20);
  // No words are broken for a tab, and all but the last two paragraphs take one line.
  for (const paragraph of [short, name, longer, two, right, center, decimal, moved]) {
    const all = paragraph.flat();
    expect(Math.max(...all.map((line) => line.top)) - Math.min(...all.map((line) => line.top))).toBeLessThan(1);
  }
});

test('a tab is as wide in a turned shape, in a scaled group and in a thumbnail', async ({ page }) => {
  // The tabs are above the middle of their paragraph, so that a place below or above it must not count as one along the line.
  const words = 'Name:\tValue\t12 and more words that go on in the lines below';
  const label = { ...text, width: 300, height: 120, text: words, format: { paragraphs: [{ tabs: [{ position: 1428750, alignment: 'right' as const }], margin_left: 228600, indent: -228600, runs: [{ text: words }] }] } };
  await render(page, [
    { ...label, id: 'upright' },
    { ...label, id: 'turned', y: 300, visual: { rotation: 30, flip_v: true } },
    { ...bounds, id: 'group', x: 600, width: 450, height: 240, type: 'group', view_width: 600, view_height: 480, visual: { rotation: -20 }, children: [{ ...label, id: 'child', x: 40, y: 60 }] },
    // A turned shape leans in a group that is stretched more in one direction: its lines and its height are no longer at a right angle.
    { ...bounds, id: 'stretched', x: 500, y: 420, width: 600, height: 120, type: 'group', view_width: 400, view_height: 240, children: [{ ...label, id: 'leaning', x: 40, y: 60, visual: { rotation: 30 } }] },
  ]);
  const widths = async (place: string) => page.locator(`${place} .document-tab`).evaluateAll((tabs) => tabs.map((tab) => parseFloat(getComputedStyle(tab).letterSpacing)));
  const [first, second, ...others] = await widths('.slide-stage');
  expect(others).toHaveLength(6);
  expect(Math.abs(first - second)).toBeGreaterThan(1);
  others.forEach((width, index) => expect(Math.abs(width - (index % 2 ? second : first))).toBeLessThan(0.2));
  const small = await widths('.thumbnail');
  expect(small).toHaveLength(8);
  small.forEach((width, index) => expect(Math.abs(width - (index % 2 ? second : first))).toBeLessThan(0.6));
});

// A line behind a line break, which Shift+Enter gives in PowerPoint, belongs to the paragraph before it.
test('a list goes on behind a line break, and the paragraph has one style for its lines', async ({ page }) => {
  const space = { kind: 'points', value: 900 } as const;
  const paragraphs: RichParagraph[] = [
    { bullet: 'numbered', alignment: 'right', space_before: space, space_after: space, runs: [{ text: 'First' }] },
    { continued: true, runs: [{ text: 'goes on' }] },
    { bullet: 'numbered', space_before: space, space_after: space, runs: [{ text: 'Second' }] },
  ];
  await render(page, [{ ...text, text: 'First\ngoes on\nSecond', format: { paragraphs } }], true);
  await expect(page.locator('.slide-stage .document-list-marker')).toHaveText(['1.', '2.']);
  const line = (index: number) => page.locator('.slide-stage .document-paragraph').nth(index);
  await expect(line(0)).toHaveCSS('margin-bottom', '0px');
  for (const [name, value] of [['margin-top', '0px'], ['margin-bottom', '12px'], ['margin-left', '36px'], ['text-indent', '0px'], ['text-align', 'right']]) await expect(line(1)).toHaveCSS(name, value);
  await page.getByRole('button', { name: 'Edit content', exact: true }).click();
  const paragraph = page.getByRole('combobox', { name: 'Paragraph', exact: true });
  await expect(paragraph.locator('option')).toHaveText(['1', '2']);
  const apply = page.getByRole('button', { name: 'Apply changes', exact: true });
  await page.getByRole('button', { name: 'Paragraph align center', exact: true }).click();
  await apply.click();
  for (const index of [0, 1]) await expect(line(index)).toHaveCSS('text-align', 'center');
  await paragraph.selectOption({ label: '2' });
  await page.getByRole('combobox', { name: 'Paragraph list', exact: true }).selectOption('bullet');
  await apply.click();
  await expect(page.locator('.slide-stage .document-list-marker')).toHaveText(['1.', '\u2022']);
});

test('an empty placeholder says what belongs there while the slide is edited', async ({ page }) => {
  const placeholder = (kind: 'title' | 'body', index: number) => ({ placeholder: { kind, index } });
  await render(page, [
    { ...text, id: 'title', height: 80, text: '', format: placeholder('title', 0) },
    { ...text, y: 180, text: '', font_size: 28, format: { ...placeholder('body', 1), bullet: 'bullet', paragraphs: [{ runs: [{ text: '' }] }] } },
    { ...text, id: 'note', y: 600, height: 60, text: '' },
  ]);
  const prompts = page.locator('.slide-stage .placeholder-prompt');
  await expect(prompts).toHaveText(['Add a title', '\u2022Add text']);
  await expect(prompts.nth(1).getByText('Add text')).toHaveCSS('font-size', '28px');
  await expect(page.locator('.thumbnail-image')).not.toContainText('Add');
  await page.getByRole('button', { name: 'Edit content', exact: true }).dblclick();
  await expect(prompts).toHaveText(['Add a title']);
  await page.keyboard.press('Escape');
  await expect(prompts).toHaveCount(2);
});

test('a text that PowerPoint shrank shows in its scale and keeps the indents of its list', async ({ page }) => {
  await render(page, [{ ...text, font_size: 40, text: 'Heading\nPoint', format: { autofit: { font_scale: 62500, line_reduction: 20000 }, paragraphs: [
    { line_spacing: { kind: 'percent', value: 90000 }, runs: [{ text: 'Heading' }] },
    { bullet: 'bullet', space_before: { kind: 'percent', value: 50000 }, runs: [{ text: 'Point', style: { font_size: 32 } }] },
  ] } }]);
  const heading = page.locator('.slide-stage .document-paragraph').first(), point = page.locator('.slide-stage .document-paragraph').nth(1);
  await expect(heading.getByText('Heading')).toHaveCSS('font-size', '25px');
  // Lines are never lower than their text, but for the part that PowerPoint took.
  await expect(heading).toHaveCSS('line-height', '20px');
  await expect(point.getByText('Point')).toHaveCSS('font-size', '20px');
  await expect(point.locator('.document-list-marker')).toHaveCSS('font-size', '20px');
  await expect(point).toHaveCSS('margin-top', '10px');
  await expect(point).toHaveCSS('margin-left', '40px');
  await expect(point).toHaveCSS('text-indent', '-28px');
});

test('a paragraph is as high as its lines, also where PowerPoint made them lower than their text', async ({ page }) => {
  const lines = (count: number) => Array.from({ length: count }, () => 'Line').join('\n');
  const paragraphs = [{ runs: [{ text: 'One' }] }, { runs: [{ text: '' }] }, { runs: [{ text: 'Two' }] }];
  await render(page, [
    { ...text, id: 'lower', height: 200, font_size: 40, text: 'One\n\nTwo', format: { autofit: { font_scale: 62500, line_reduction: 20000 }, paragraphs: paragraphs.map((paragraph) => ({ ...paragraph, line_spacing: { kind: 'percent' as const, value: 100000 } })) } },
    { ...text, id: 'full', y: 300, height: 200, font_size: 25, text: 'One\n\nTwo', format: { paragraphs: paragraphs.map((paragraph) => ({ ...paragraph, line_spacing: { kind: 'percent' as const, value: 90000 } })) } },
    { ...text, id: 'plain', x: 900, width: 200, height: 300, font_size: 20, text: lines(3) },
  ]);
  // Without the scale of the page in the editor.
  const heights = (id: string) => page.locator(`.slide-stage [data-element-id="${id}"] .document-paragraph`).evaluateAll((nodes) => nodes.map((node) => (node as HTMLElement).offsetHeight));
  expect(await heights('lower')).toEqual([20, 20, 20]);
  expect(await heights('full')).toEqual([25, 25, 25]);
  expect(await heights('plain')).toEqual([23, 23, 23]);
});

test('table dimensions, merged followers and rich cell styles render as a native table', async ({ page }) => {
  await render(page, [{ ...bounds, type: 'table', rows: [['Merged', '', 'C'], ['', '', 'D'], ['E', 'F', 'G']], font_size: 22, format: {
    column_widths: { unit: 'relative', values: [1, 2, 1] }, row_heights: { unit: 'absolute', values: [160, 160, 160] }, merges: [{ row: 0, column: 0, row_span: 2, col_span: 2 }],
    cells: [{ row: 0, column: 0, style: { fill: 'AAFFCC', outline: { color: 'CC0000', width: 3 }, padding: { left: 12, right: 14, top: 10, bottom: 8 }, vertical: 'middle', text_style: { bold: true }, text_format: { paragraphs: [{ runs: [{ text: 'Merged', style: { italic: true } }] }] } } }],
  } }]);
  const table = page.locator('.slide-stage table');
  await expect(table.locator('th, td')).toHaveCount(6);
  const anchor = table.getByRole('columnheader', { name: 'Merged' });
  await expect(anchor).toHaveAttribute('rowspan', '2');
  await expect(anchor).toHaveAttribute('colspan', '2');
  await expect(anchor).toHaveCSS('background-color', 'rgb(170, 255, 204)');
  await expect(anchor).toHaveCSS('padding-left', '12px');
  await expect(anchor).toHaveCSS('border-top-width', '3px');
  await expect(anchor.locator('span').last()).toHaveCSS('font-style', 'italic');
  const widths = await table.locator('col').evaluateAll((nodes) => nodes.map((node) => (node as HTMLElement).style.width));
  expect(widths).toEqual(['25%', '50%', '25%']);
});

test('visual rendering keeps hidden ink absent and uses safe SVG paths, masks and unique gradients', async ({ page }) => {
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#087f73"/></svg>';
  const fallback = (await sharp({ create: { width: 10, height: 10, channels: 4, background: '#087f73' } }).png().toBuffer()).toString('base64');
  await render(page, [
    { ...text, id: 'hidden', visual: { hidden: true } },
    { ...bounds, id: 'vector', type: 'polygon', points: [[0, 0], [0.2, 1], [0.8, 0], [1, 1]], fill: 'FF0000', stroke: '202525', stroke_width: 2, visual: { gradient: { kind: 'linear', angle: 45, stops: [{ offset: 0, color: 'FF0000', opacity: 1 }, { offset: 1, color: '0000FF', opacity: 0.4 }] }, path: { commands: [{ op: 'move', point: [0, 0] }, { op: 'cubic', control1: [0.2, 1], control2: [0.8, 0], point: [1, 1] }] } } },
    { ...bounds, id: 'svg', type: 'picture', width: 120, height: 120, base64: fallback, mime_type: 'image/png', alt: 'Synthetic SVG', crop: { left: 0, right: 0, top: 0, bottom: 0 }, svg, visual: { picture_mask: 'ellipse' } },
  ]);
  await expect(page.locator('.slide-stage [data-element-id="hidden"] .slide-text')).toHaveCount(0);
  const vector = page.locator('.slide-stage [data-element-id="vector"]');
  await expect(vector.locator('path[d*="C"]')).toHaveAttribute('fill', /^url\(#/);
  await expect(vector.locator('linearGradient stop')).toHaveCount(2);
  const ids = await page.locator('linearGradient').evaluateAll((nodes) => nodes.map((node) => node.id));
  expect(new Set(ids).size).toBe(ids.length);
  const image = page.locator('.slide-stage img');
  await expect(image).toHaveAttribute('src', /^data:image\/svg\+xml;base64,/);
  await expect(image).toHaveJSProperty('naturalWidth', 10);
  await expect(image.locator('..')).toHaveCSS('clip-path', /^path\("M 0 60 C 0 26\.86/);
  await image.evaluate((node) => node.dispatchEvent(new Event('error')));
  await expect(image).toHaveAttribute('src', `data:image/png;base64,${fallback}`);
  await expect(image).toHaveJSProperty('naturalWidth', 10);
});

for (const [kind, primitive] of [['combo', '.recharts-line'], ['bubble', '.recharts-scatter'], ['radar', '.recharts-radar'], ['radar_filled', '.recharts-radar'], ['percent_stacked_bar', '.recharts-bar']] as const) {
  test(`${kind} uses its actual chart family`, async ({ page }) => {
    const errors = await render(page, [{ ...bounds, type: 'chart', kind, categories: kind === 'bubble' ? ['1', '2', '3'] : ['A', 'B', 'C'], series: [
      { name: 'One', values: [10, 20, 30], color: '087F73', kind: kind === 'combo' ? 'column' : undefined, bubble_sizes: kind === 'bubble' ? [1, 4, 9] : undefined },
      { name: 'Two', values: [30, 20, 10], color: 'CC5847', kind: kind === 'combo' ? 'line' : undefined, axis: kind === 'combo' ? 'secondary' : undefined, bubble_sizes: kind === 'bubble' ? [9, 4, 1] : undefined },
    ], options: { legend: 'top', data_labels: { show_value: true } } }]);
    const chart = page.locator('.slide-stage [role="img"]');
    await expect(chart.locator(primitive).first()).toBeVisible();
    if (kind === 'percent_stacked_bar') await expect(chart.getByText('100%', { exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  });
}

test('chart axes and actual-value labels honor options and retain a zero baseline', async ({ page }) => {
  await render(page, [{ ...bounds, type: 'chart', kind: 'column', categories: ['A', 'B'], series: [{ name: 'Revenue', values: [12, 18], color: '087F73', error_bars: { kind: 'fixed_value', value: 2 } }], options: { legend: 'hidden', primary_axis: { min: 0, max: 20, major_unit: 5, number_format: '0.0' }, data_labels: { show_value: true, number_format: '0.00' } } }]);
  const chart = page.locator('.slide-stage [data-core-preview]');
  await expect(chart).toHaveAttribute('data-core-preview', 'ready', { timeout: 20_000 });
  const result = await chart.locator('img').evaluate((image: HTMLImageElement) => {
    const source = decodeURIComponent(image.src.slice(image.src.indexOf(',') + 1));
    const svg = new DOMParser().parseFromString(source, 'image/svg+xml');
    return { labels: [...svg.querySelectorAll('title')].map(node => node.textContent), errors: svg.querySelectorAll('line[stroke-width="1.5"]').length, bars: [...svg.querySelectorAll('rect[fill="#087F73"]')].map(node => Number(node.getAttribute('y')) + Number(node.getAttribute('height'))) };
  });
  expect(result.labels).toContain('5.0');
  expect(result.labels).toContain('12.00');
  expect(result.errors).toBe(6);
  expect(result.bars).toHaveLength(2);
  expect(result.bars[0]).toBeCloseTo(result.bars[1]);
});

test('chartEx funnel and waterfall use distinct geometry and explicit totals', async ({ page }, testInfo) => {
  const errors = await render(page, [
    { ...bounds, id: 'funnel', width: 540, height: 430, type: 'chart', kind: 'funnel' as ChartKind, categories: ['Start', 'Middle', 'End'], series: [{ name: 'Synthetic funnel', color: '087F73', values: [120,80,40] }] },
    { ...bounds, id: 'waterfall', x: 660, width: 540, height: 430, type: 'chart', kind: 'waterfall' as ChartKind, categories: ['Start', 'Change', 'Total'], series: [{ name: 'Synthetic waterfall', color: '087F73', values: [120,-80,40] }], options: JSON.parse('{"waterfall_totals":[0,2]}') },
  ]);
  const funnel = page.locator('.slide-stage [data-chart-layout="funnel"]');
  const waterfall = page.locator('.slide-stage [data-chart-layout="waterfall"]');
  await expect(funnel.locator('.recharts-trapezoid')).toHaveCount(3);
  await expect(funnel.locator('.recharts-bar')).toHaveCount(0);
  await expect(waterfall.locator('.recharts-bar-rectangle')).toHaveCount(3);
  const ranges = await page.evaluate(async () => {
    const path = '/src/chart-render.ts';
    const helpers = await import(path);
    return helpers.waterfallData({ kind: 'waterfall', categories: ['Start','Change','Total'], series: [{ name: 'Series', color: '087F73', values: [120,-80,40] }], options: { waterfall_totals: [0,2] } });
  });
  expect(ranges.map((entry: { range: number[] }) => entry.range)).toEqual([[0,120],[120,40],[0,40]]);
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 960 });
    await page.evaluate(async () => { await document.fonts.ready; });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await expect(funnel).toHaveAttribute('data-preview-warnings', /Office/);
    await expect(waterfall).toHaveAttribute('data-preview-warnings', /Office/);
    await page.screenshot({ path: testInfo.outputPath(`chartex-${width}.png`) });
  }
  expect(errors).toEqual([]);
});

// The core draws a chart with a designed look as a picture, which has no texts for a screen reader.
test('a designed funnel and waterfall still tell their values and which steps are totals', async ({ page }) => {
  const chart = { ...bounds, y: 80, width: 540, height: 430, type: 'chart' as const };
  await render(page, [
    { ...chart, id: 'funnel', kind: 'funnel', categories: ['Start', 'Middle', 'End'], series: [{ name: 'Synthetic funnel', color: '@accent1', values: [120, 80, 40] }], options: { style: { text_size: 14 } } },
    { ...chart, id: 'waterfall', x: 660, kind: 'waterfall', categories: ['Start', 'Change', 'Total'], series: [{ name: 'Synthetic waterfall', color: '@accent1', values: [120, -80, 40] }], options: { waterfall_totals: [0, 2], style: { text_size: 14 } } },
  ]);
  const shown = (id: string) => page.locator(`.slide-stage [data-element-id="${id}"] [data-core-preview="ready"] img`);
  await expect(shown('funnel')).toHaveAttribute('alt', 'funnel chart: Start 120, Middle 80, End 40', { timeout: 20_000 });
  await expect(shown('waterfall')).toHaveAttribute('alt', 'waterfall chart: Start 120 (total), Change -80, Total 40 (total)', { timeout: 20_000 });
});

// The list of slides stands before the slide in the page, and a deck has more charts than anybody sees at once.
test('the core draws the chart of the open slide first, and those in the list when somebody sees them', async ({ page }) => {
  const slides = Array.from({ length: 12 }, (_, index) => ({ id: `slide-${index + 1}`, title: `Chart ${index + 1}`, notes: '', background: 'FFFFFF', elements: [
    { ...bounds, id: `chart-${index + 1}`, type: 'chart', kind: 'column', categories: ['A', 'B'], series: [{ name: 'Series', values: [index + 1, 2], color: '087F73' }], options: { style: { text_size: 14 } } },
  ] }));
  const drawn: string[] = [];
  const opened = Promise.withResolvers<void>();
  await page.route('**/api/core', async (route) => {
    const request = route.request().postDataJSON();
    if (request.op === 'create_presentation') return route.fulfill({ json: { version: 1, id: 'many-charts', revision: 0, hash: 'synthetic', sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Synthetic charts', width: 1280, height: 720, slides } } });
    if (request.op === 'render_element_preview') { drawn.push(request.element.id); await opened.promise; }
    await route.continue();
  });
  const small = page.locator('.thumbnail');
  const seen = () => page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
  await page.goto('/');
  await expect.poll(() => drawn).toEqual(['chart-1']);
  // While the first picture is made somebody opens the third slide and looks at the end of the list.
  await small.nth(2).click();
  await expect(page.locator('.slide-stage [data-element-id="chart-3"] [data-core-preview]')).toHaveAttribute('data-core-preview', 'pending');
  await small.last().scrollIntoViewIfNeeded();
  await seen();
  opened.resolve();
  await expect(small.last().locator('[data-core-preview]')).toHaveAttribute('data-core-preview', 'ready', { timeout: 20_000 });
  expect(drawn.slice(0, 2)).toEqual(['chart-1', 'chart-3']);
  expect(drawn).not.toContain('chart-2');
  await small.nth(1).scrollIntoViewIfNeeded();
  await expect(small.nth(1).locator('[data-core-preview]')).toHaveAttribute('data-core-preview', 'ready', { timeout: 20_000 });
  await expect(page.locator('.slide-stage [data-core-preview]')).toHaveAttribute('data-core-preview', 'ready');
  expect(new Set(drawn).size).toBe(drawn.length);
});

test('an edit in Studio keeps the parts of a chart look that still fit the chart', async ({ page }) => {
  await render(page, [text]);
  const looks = await page.evaluate(async () => {
    const path = '/src/chart-render.ts';
    const { refitLook } = await import(path);
    const chart = (kind: string, style: object) => ({ kind, categories: ['Start','Change','Total'], series: [{ name: 'Series', color: '@accent1', values: [120,-80,40] }], options: { style: { text_size: 18, ...style } } });
    const [waterfall, column] = [chart('waterfall', { fall_color: '@accent6' }), chart('column', { highlight: [0, 2], series_title: false })];
    const looks = [refitLook(waterfall, waterfall), refitLook({ ...column, categories: ['Start','Change'] }, column), refitLook({ ...column, kind: 'waterfall' }, column)];
    return looks.map((look) => JSON.parse(JSON.stringify(look.options.style)));
  });
  expect(looks).toEqual([{ text_size: 18, fall_color: '@accent6' }, { text_size: 18, highlight: [0], series_title: false }, { text_size: 18 }]);
});

test('a chart of another kind leaves behind what that kind does not have', async ({ page }) => {
  await render(page, [text]);
  const options = await page.evaluate(async () => {
    const path = '/src/chart-render.ts';
    const { refitLook } = await import(path);
    const turn = (from: string, to: string, options: object, set: object = {}) => {
      const chart = { kind: from, categories: ['A', 'B'], series: [{ name: 'Series', color: '@accent1', values: [1, 2] }], options };
      return JSON.parse(JSON.stringify(refitLook({ ...chart, kind: to, options: { ...options, ...set } }, chart).options));
    };
    const style = { text_size: 18 };
    const own = { style, primary_axis: { label_position: 'hidden' }, data_labels: { show_value: true, show_percent: false } };
    return [
      // A pie has no axes.
      turn('bar', 'doughnut', { style, category_axis: { reverse: false }, primary_axis: { min: 0 }, legend: 'right' }),
      turn('combo', 'pie', { primary_axis: { max: 50 }, secondary_axis: { min: 0 }, data_labels: { show_value: true } }),
      // The core takes back what the look has set for its bars, and gives a pie labels of its own. It does the same the other way round.
      turn('column', 'pie3d', own),
      turn('pie', 'column', { style, data_labels: { show_percent: true, show_value: false }, legend: 'bottom' }),
      // Once the bars have become a line, it does not know any more who has hidden the axis.
      turn('line', 'pie', own),
      // It also turns the order of the categories.
      turn('column', 'bar', { style, category_axis: { reverse: false } }),
      // Columns have no shares of a whole, and each kind has its own places for its labels.
      turn('pie', 'column', { style, data_labels: { show_percent: true, show_value: true, number_format: '0.0%', position: 'best_fit' } }),
      turn('pie', 'bar', { data_labels: { show_percent: true, show_value: true, number_format: '#,##0', position: 'outside_end' } }),
      // A name beside the shares stays, without the format of the shares.
      turn('pie', 'line', { style, data_labels: { show_percent: true, show_category_name: true }, legend: 'right' }),
      turn('pie', 'column', { data_labels: { show_percent: true, show_series_name: true, number_format: '0.0%', position: 'outside_end' } }),
      turn('doughnut', 'area', { data_labels: { show_percent: true, number_format: '0.0%' }, legend: 'top' }),
      turn('pie', 'doughnut', { data_labels: { show_percent: true, position: 'outside_end' } }),
      turn('column', 'stacked_column', { data_labels: { show_value: true, position: 'outside_end' } }),
      turn('column', 'area', { data_labels: { show_value: true, position: 'center' } }),
      // The axis of a stack of shares ends at 100 %.
      turn('column', 'percent_stacked_column', { primary_axis: { min: 0, max: 200, number_format: '#,##0', label_position: 'low' } }),
      // A funnel has neither axes nor labels that somebody can set.
      turn('column', 'funnel', { ...own, legend: 'top' }),
      // The axis below points counts. The one below columns names them, and it still runs the way that somebody has set.
      turn('scatter', 'column', { style, category_axis: { min: 0, max: 10, major_unit: 2, minor_unit: 1, reverse: true, number_format: '0.0' }, primary_axis: { max: 8 } }),
      turn('bubble', 'line', { category_axis: { log_base: 10, label_position: 'low' } }),
      turn('scatter', 'bubble', { category_axis: { min: 0, max: 10 } }),
      // Without the lines of a combination nothing stands on the second axis.
      turn('combo', 'column', { primary_axis: { max: 50 }, secondary_axis: { min: 0 } }),
      // What somebody sets together with the new kind is meant for that one.
      turn('percent_stacked_column', 'column', { primary_axis: { min: 0.2, max: 1, number_format: '0%' } }, { primary_axis: { min: 0.2, max: 500, number_format: '#,##0' } }),
      turn('stacked_bar', 'percent_stacked_bar', { category_axis: { reverse: true } }, { primary_axis: { max: 1, major_unit: 0.25, number_format: '0%' } }),
      turn('pie', 'column', { data_labels: { show_percent: true, number_format: '0.0%' } }, { data_labels: { show_percent: true, show_value: true, number_format: '0%' } }),
      // The data of a family stay behind, and those that two kinds share go along.
      turn('waterfall', 'column', { waterfall_totals: [0, 1], legend: 'top', style: { ...style, fall_color: '@accent6' } }),
      turn('waterfall', 'funnel', { waterfall_totals: [] }),
      turn('treemap', 'sunburst', { hierarchy: { paths: [['North', 'A'], ['South', 'B']], parent_labels: 'banner' } }),
      turn('sunburst', 'treemap', { hierarchy: { paths: [['North', 'A'], ['South', 'B']] } }),
      turn('treemap', 'pie', { hierarchy: { paths: [['North', 'A'], ['South', 'B']] }, legend: 'right' }),
      turn('histogram', 'column', { histogram: { samples: [1, 2], binning: { rule: 'count', count: 2 }, interval_closed: 'left' } }),
      turn('box_whisker', 'bar', { box_whisker: { samples: [[1, 2, 3, 4], [2, 3, 4, 5]], quartile_method: 'inclusive', mean_line: false, mean_marker: true, nonoutliers: false, outliers: true } }),
      // What somebody sets together with the new kind is its data.
      turn('column', 'waterfall', { legend: 'top' }, { waterfall_totals: [1] }),
    ];
  });
  const style = { text_size: 18 };
  expect(options).toEqual([
    { style, legend: 'right' },
    { data_labels: { show_value: true } },
    { style, primary_axis: { label_position: 'hidden' }, data_labels: { show_value: true, show_percent: false } },
    { style, data_labels: { show_percent: true, show_value: false }, legend: 'bottom' },
    { style, data_labels: { show_value: true, show_percent: false } },
    { style, category_axis: { reverse: false } },
    { style, data_labels: { show_value: true } },
    { data_labels: { show_value: true, number_format: '#,##0', position: 'outside_end' } },
    { style, data_labels: { show_category_name: true }, legend: 'right' },
    { data_labels: { show_series_name: true, position: 'outside_end' } },
    { legend: 'top' },
    { data_labels: { show_percent: true } },
    { data_labels: { show_value: true } },
    { data_labels: { show_value: true, position: 'center' } },
    { primary_axis: { label_position: 'low' } },
    { style, legend: 'top' },
    { style, category_axis: { reverse: true, number_format: '0.0' }, primary_axis: { max: 8 } },
    { category_axis: { label_position: 'low' } },
    { category_axis: { min: 0, max: 10 } },
    { primary_axis: { max: 50 } },
    { primary_axis: { max: 500, number_format: '#,##0' } },
    { category_axis: { reverse: true }, primary_axis: { max: 1, major_unit: 0.25, number_format: '0%' } },
    { data_labels: { show_value: true, number_format: '0%' } },
    { legend: 'top', style: { ...style, fall_color: '@accent6' } },
    {},
    { hierarchy: { paths: [['North', 'A'], ['South', 'B']] } },
    { hierarchy: { paths: [['North', 'A'], ['South', 'B']] } },
    { legend: 'right' },
    {},
    {},
    { legend: 'top', waterfall_totals: [1] },
  ]);
});

test('the core takes a chart of points, a combination or one with data of its own as one of another kind', async ({ page }) => {
  await render(page, [text]);
  const result = await page.evaluate(async () => {
    const load = (path: string) => import(path);
    const [{ refitLook }, { core }] = await Promise.all([load('/src/chart-render.ts'), load('/src/api.ts')]);
    const chart = { id: 'chart', type: 'chart', x: 80, y: 80, width: 800, height: 480, categories: ['1', '4', '9'] };
    const measured = { name: 'Measured', color: '@accent1', values: [3, 5, 7], trendline: { kind: 'linear' } };
    const errors = (direction: string) => ({ error_bars: { kind: 'fixed_value', value: 1, direction } });
    const points = { category_axis: { min: 0, max: 10, major_unit: 2, minor_unit: 1, reverse: true } };
    const plain = { name: 'Measured', color: '@accent1', values: [3, 5, 7] };
    const levels = { paths: [['North', '1'], ['North', '4'], ['South', '9']] };
    const charts = [
      { ...chart, kind: 'scatter', series: [{ ...measured, ...errors('x') }], options: points },
      { ...chart, kind: 'bubble', series: [{ ...measured, ...errors('y'), bubble_sizes: [1, 2, 3] }], options: { ...points, style: { text_size: 14 } } },
      { ...chart, kind: 'combo', series: [{ ...measured, kind: 'column' }, { ...measured, name: 'Share', kind: 'line', axis: 'secondary' }], options: { secondary_axis: { min: 0, max: 10 } } },
      { ...chart, kind: 'pie', series: [plain], options: { data_labels: { show_percent: true, show_series_name: true, show_category_name: true, number_format: '0.0%', position: 'best_fit' } } },
      { ...chart, kind: 'waterfall', series: [plain], options: { waterfall_totals: [0, 2], style: { text_size: 14, fall_color: '@accent6' } } },
      { ...chart, kind: 'treemap', series: [plain], options: { hierarchy: { ...levels, parent_labels: 'banner' } } },
      { ...chart, kind: 'sunburst', series: [plain], options: { hierarchy: levels, style: { text_size: 14 } } },
    ];
    const refused: string[] = [];
    const turned: Record<string, object> = {};
    const document = (element: object) => core({ op: 'new_document', id: 'turned', deck: { version: 1, title: 'Turned', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Chart', notes: '', background: 'FFFFFF', elements: [element] }] } });
    for (const before of charts) for (const kind of ['column', 'bar', 'line', 'area', 'scatter', 'stacked_column', 'percent_stacked_bar', 'column3d', 'radar', ...(before.series.length === 1 ? ['pie', 'doughnut', 'funnel'] : []), ...('hierarchy' in before.options ? ['treemap', 'sunburst'] : [])]) {
      if (kind === before.kind) continue;
      const element = refitLook({ ...before, kind }, before);
      turned[`${before.kind} ${kind}`] = JSON.parse(JSON.stringify(element.series[0]));
      try { await document(element); }
      catch (error) { refused.push(`${before.kind} to ${kind}: ${error instanceof Error ? error.message : error}`); }
    }
    // The look hides the value axis of the bars of a report behind their labels. An edit in Studio replaces the chart in the document, and the core takes
    // back both for a pie, but not once the bars have become a line, a stack or bars with a trendline.
    const shares: object[] = [];
    for (const [kind, series] of [['bar', plain], ['line', plain], ['stacked_column', plain], ['column', measured]] as const) {
      const before = { ...chart, kind, series: [series], options: { style: { text_size: 14 }, primary_axis: { label_position: 'hidden' }, data_labels: { show_value: true } } };
      const made = await document(before);
      const value = JSON.parse(JSON.stringify(refitLook({ ...before, kind: 'pie' }, before)));
      const transaction = { expected_revision: made.revision, expected_hash: made.hash, operations: [{ op: 'replace', path: '/deck/slides/0/elements/0', value }] };
      const labels = (await core({ op: 'transaction', document: made, transaction })).document.deck.slides[0].elements[0].options.data_labels;
      shares.push([kind, labels.show_percent, labels.show_value]);
    }
    return { refused, turned, shares };
  });
  expect(result.refused).toEqual([]);
  expect(result.shares).toEqual([['bar', true, false], ['line', false, true], ['stacked_column', false, true], ['column', false, true]]);
  const plain = { name: 'Measured', color: '@accent1', values: [3, 5, 7] };
  // What the new kind can have as well stays.
  expect(result.turned['scatter column']).toEqual({ ...plain, trendline: { kind: 'linear' } });
  expect(result.turned['bubble column']).toEqual({ ...plain, trendline: { kind: 'linear' }, error_bars: { kind: 'fixed_value', value: 1, direction: 'y' } });
  expect(result.turned['combo line']).toEqual({ ...plain, trendline: { kind: 'linear' } });
  expect(result.turned['scatter pie']).toEqual(plain);
});

test('the core takes a trendline and error bars after any change of their kind', async ({ page }) => {
  await render(page, [text]);
  const result = await page.evaluate(async () => {
    const load = (path: string) => import(path);
    const [{ fittedTrend, fittedErrors }, { core }] = await Promise.all([load('/src/chart-render.ts'), load('/src/api.ts')]);
    const all = { order: 3, period: 2, intercept: 1, forward: 1, backward: 0.5, display_equation: true, display_r_squared: true };
    // What each kind cannot be without. A person gives it after the change.
    const trends = { linear: {}, exponential: {}, logarithmic: {}, polynomial: { order: 2 }, power: {}, moving_average: { period: 2 } };
    const lists = { value: 2, plus: [1, 1, 1, 1], minus: [1, 1, 1, 1] };
    const errors = { fixed_value: { value: 1 }, percentage: { value: 5 }, standard_deviation: { value: 1 }, standard_error: {}, custom: {} };
    const refused: string[] = [];
    const attempt = async (name: string, settings: object) => {
      const chart = { id: 'chart', type: 'chart', x: 80, y: 80, width: 800, height: 480, kind: 'line', categories: ['1', '2', '3', '4'], series: [{ name: 'Measured', color: '@accent1', values: [3, 5, 7, 8], ...settings }] };
      try { await core({ op: 'new_document', id: 'fitted', deck: { version: 1, title: 'Fitted', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Chart', notes: '', background: 'FFFFFF', elements: [chart] }] } }); }
      catch (error) { refused.push(`${name}: ${error instanceof Error ? error.message : error}`); }
    };
    for (const [kind, needed] of Object.entries(trends)) await attempt(kind, { trendline: { ...fittedTrend({ ...all, kind }), ...needed } });
    for (const [kind, needed] of Object.entries(errors)) for (const bar_type of ['both', 'plus', 'minus']) await attempt(`${kind} ${bar_type}`, { error_bars: { ...fittedErrors({ ...lists, kind, bar_type }), ...needed } });
    return { refused, kept: [fittedTrend({ ...all, kind: 'linear' }), fittedErrors({ ...lists, kind: 'percentage' }), fittedErrors({ ...lists, kind: 'custom', bar_type: 'plus' })] };
  });
  expect(result.refused).toEqual([]);
  expect(result.kept).toEqual([
    { kind: 'linear', intercept: 1, forward: 1, backward: 0.5, display_equation: true, display_r_squared: true }, { kind: 'percentage', value: 2 }, { kind: 'custom', bar_type: 'plus', plus: [1, 1, 1, 1] },
  ]);
});

test('all eighteen kinds remain bounded on desktop and mobile with fonts ready', async ({ page }, testInfo) => {
  const kinds: ChartKind[] = ['column', 'bar', 'line', 'pie', 'doughnut', 'area', 'scatter', 'stacked_column', 'stacked_bar', 'percent_stacked_column', 'percent_stacked_bar', 'combo', 'bubble', 'radar', 'radar_filled', 'column3d', 'bar3d', 'pie3d'];
  const errors = await render(page, kinds.map((kind, index) => ({ ...bounds, id: kind, type: 'chart', kind, x: 12 + index % 6 * 210, y: 12 + Math.floor(index / 6) * 230, width: 200, height: 210, categories: ['1', '2', '3'], series: [{ name: 'Series', values: [1, 2, 3], color: '087F73', kind: kind === 'combo' ? 'line' : undefined, bubble_sizes: kind === 'bubble' ? [1, 2, 3] : undefined }] })));
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 960 });
    await page.evaluate(async () => { await document.fonts.ready; });
    await expect(page.locator('.slide-stage .recharts-wrapper > .recharts-surface')).toHaveCount(18);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    const escaped = await page.locator('.slide-stage .recharts-wrapper > .recharts-surface').evaluateAll((nodes) => nodes.filter((node) => { const outer = node.closest('[data-element-id]')!.getBoundingClientRect(); const box = node.getBoundingClientRect(); return box.left < outer.left - 1 || box.top < outer.top - 1 || box.right > outer.right + 1 || box.bottom > outer.bottom + 1; }).length);
    expect(escaped).toBe(0);
    await page.screenshot({ path: testInfo.outputPath(`document-render-${width}.png`) });
  }
  await expect(page.locator('.slide-stage [data-element-id="column3d"] [role="img"]')).toHaveAttribute('title', /2D projection/);
  expect(errors).toEqual([]);
});

test('run decorations override inherited underline and table highlights do not replace cell fill', async ({ page }) => {
  await render(page, [
    { ...text, id: 'decoration', format: { underline: true, paragraphs: [{ runs: [{ text: 'Underlined' }, { text: 'Plain', style: { underline: false } }] }] } },
    { ...bounds, id: 'highlight-table', y: 300, height: 120, type: 'table', font_size: 24, rows: [['Highlighted']], format: { cells: [{ row: 0, column: 0, style: { fill: 'AAFFCC', text_style: { highlight: 'FFFF00', baseline: -20000, language: 'en-US' } } }] } },
  ]);
  const plain = page.locator('.slide-stage').getByText('Plain', { exact: true });
  const inheritedDecoration = await plain.evaluate((node) => { const decorated: string[] = []; for (let parent = node.parentElement; parent; parent = parent.parentElement) if (getComputedStyle(parent).textDecorationLine.includes('underline')) decorated.push(parent.className); return decorated; });
  expect(inheritedDecoration).toEqual([]);
  await expect(page.locator('.slide-stage').getByText('Underlined', { exact: true })).toHaveCSS('text-decoration-line', 'underline');
  await expect(page.locator('.slide-stage th')).toHaveCSS('background-color', 'rgb(170, 255, 204)');
  await expect(page.locator('.slide-stage th span[lang="en-US"]')).toHaveCSS('background-color', 'rgb(255, 255, 0)');
});

test('visual transforms preserve legacy shape rotation, child coordinates and editor hitboxes', async ({ page }) => {
  await render(page, [
    { ...bounds, id: 'shape', type: 'shape', preset: 'roundRect', width: 180, height: 100, text: 'Shape', font_size: 22, bold: false, color: '000000', rotation: 30, fill: 'AAFFCC', stroke: 'CC0000', stroke_width: 3, visual: { flip_h: true, opacity: 0.3, adjustments: [{ name: 'adj', value: 30000 }] } },
    { ...bounds, id: 'group', x: 400, width: 400, height: 200, type: 'group', view_width: 800, view_height: 400, visual: { rotation: 15 }, children: [{ ...text, id: 'child', x: 40, y: 60, width: 200, height: 120, text: 'Child', visual: { flip_v: true } }] },
  ]);
  const shape = page.locator('.slide-stage [data-element-id="shape"]');
  await expect(shape.getByRole('button', { name: 'Edit shape', exact: true })).toBeVisible();
  await expect(shape.locator('.document-ink')).toHaveCSS('transform', 'matrix(-1, 0, 0, 1, 0, 0)');
  await expect(shape.locator('.preset-shape path')).toHaveAttribute('fill-opacity', '0.3');
  await expect(shape.locator('.preset-shape path')).not.toHaveAttribute('stroke-opacity');
  // The form is mirrored with the frame; its words are mirrored back.
  await expect(shape.locator('.slide-text')).toHaveCSS('transform', 'matrix(-1, 0, 0, 1, 0, 0)');
  const group = page.locator('.slide-stage [data-element-id="group"]');
  const child = group.getByText('Child', { exact: true });
  await expect(child).toBeVisible();
  expect(await child.evaluate((node) => { let parent = node.parentElement; while (parent && parent.style.left !== '40px') parent = parent.parentElement; return parent?.style.top; })).toBe('60px');
});

test('a side of an object that stands on its side at the edge of a slide is drawn without the other one', async ({ page }) => {
  await render(page, [{ ...bounds, id: 'side', type: 'shape', preset: 'rect', x: 1110, y: 300, width: 300, height: 40, text: '', font_size: 22, bold: false, color: '000000', rotation: 90, fill: 'AAFFCC', stroke: 'CC0000', stroke_width: 0 }], true);
  const side = page.locator('.slide-stage [data-element-id="side"]');
  const size = () => side.evaluate((node) => [(node as HTMLElement).offsetWidth, (node as HTMLElement).offsetHeight]);
  await side.getByRole('button', { name: 'Edit side', exact: true }).click();
  const handle = page.getByRole('button', { name: 'Resize side', exact: true });
  const start = (await handle.boundingBox())!, scale = (await page.locator('.slide-stage').boundingBox())!.width / 1280;
  // Turned clockwise, it gets lower toward the right.
  await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
  await page.mouse.down();
  await page.mouse.move(start.x + start.width / 2 + 20 * scale, start.y + start.height / 2, { steps: 4 });
  await expect.poll(size).toEqual([300, 20]);
  await page.mouse.up();
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled();
  expect(await size()).toEqual([300, 20]);
  await handle.focus();
  await page.keyboard.press('ArrowUp');
  await expect.poll(size).toEqual([300, 19]);
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

// A pentagon leaves room for its words at one side only. In a mirrored group that room changes sides and the words keep their width, so they can reach over the
// frame, where a padding would have to be negative.
test('the words of a shape in a mirrored group move with its form and keep their width', async ({ page }) => {
  const step = (id: string, y: number, format?: Extract<Element, { type: 'shape' }>['format']): Element => ({ id, type: 'shape', preset: 'homePlate', x: 0, y, width: 200, height: 100, text: 'One step of the way', font_size: 22, bold: false, color: '000000', rotation: 0, fill: 'AAFFCC', stroke: 'CC0000', stroke_width: 0, ...(format ? { format } : {}) });
  await render(page, [{ ...bounds, id: 'group', type: 'group', width: 200, height: 220, view_width: 200, view_height: 220, visual: { flip_h: true }, children: [step('own', 0, { padding: { left: 0, top: 0, right: 0, bottom: 0 } }), step('usual', 120)] }]);
  const words = await page.locator('.slide-stage [data-element-id="group"] .slide-text').evaluateAll((nodes) => nodes.map((node) => {
    const [box, frame, style] = [node.getBoundingClientRect(), node.closest('.document-ink')!.getBoundingClientRect(), getComputedStyle(node)];
    const scale = frame.width / 200;
    return { start: Math.round((box.left - frame.left) / scale), width: Math.round(box.width / scale), padding: [style.paddingLeft, style.paddingRight] };
  }));
  expect(words).toEqual([{ start: 25, width: 200, padding: ['0px', '0px'] }, { start: 25, width: 200, padding: ['0px', '25px'] }]);
});

test('chart calculations are bounded and preserve actual labels, asymmetric errors and fitted values', async ({ page }) => {
  await render(page, [text]);
  const result = await page.evaluate(async () => {
    const path = '/src/chart-render.ts';
    const helpers = await import(path);
    const apiPath = '/src/api.ts';
    const { core } = await import(apiPath);
    const series = { name: 'Linear', values: [3, 5, 7], color: '087F73', trendline: { kind: 'linear', display_equation: true, display_r_squared: true } };
    const projection = (entry: unknown) => core({ op: 'compute_chart_presentation', kind: 'scatter', categories: ['1','2','3'], series: [entry] });
    return {
      bounded: helpers.axisTicks({ major_unit: 1e-12 }, [0, 1]),
      logarithmic: helpers.axisTicks({ log_base: 2 }, [1, 16]),
      domain: helpers.axisDomain(undefined, [12, 18]),
      negative: helpers.numberFormat(-1234.5, '#,##0.00;(#,##0.00)'),
      literal: helpers.numberFormat(12, '"Revenue "0.00'),
      fit: (await projection(series)).series[0].trend,
      moving: (await projection({ ...series, trendline: { kind: 'moving_average', period: 2 } })).series[0].trend,
      custom: (await projection({ ...series, error_bars: { kind: 'custom', plus: [1, 2, 3], bar_type: 'plus' } })).series[0].errors[1],
      percentage: (await projection({ ...series, error_bars: { kind: 'percentage', value: 10 } })).series[0].errors[1],
      standard: (await projection({ ...series, error_bars: { kind: 'standard_deviation', value: 1 } })).series[0].errors[0],
      standardError: (await projection({ ...series, error_bars: { kind: 'standard_error' } })).series[0].errors[1],
      warnings: helpers.chartWarnings({ kind: 'column3d', categories: ['1', '2', '3'], series: [{ ...series, trendline: { kind: 'polynomial', order: 2 } }] }),
    };
  });
  expect(result.bounded).toBeUndefined();
  expect(result.logarithmic).toEqual([1, 2, 4, 8, 16]);
  expect(result.domain).toEqual([0, 18]);
  expect(result.negative).toBe('(1,234.50)');
  expect(result.literal).toBe('Revenue 12.00');
  expect(result.fit.points[0].y).toBeCloseTo(3);
  expect(result.fit.points.at(-1).y).toBeCloseTo(7);
  expect(result.fit.equation).toContain('z =');
  expect(result.fit.r_squared).toBeCloseTo(1);
  expect(result.moving.points).toEqual([{ x: 2, y: 4 }, { x: 3, y: 6 }]);
  expect([result.custom.lower.y, result.custom.upper.y]).toEqual([5,7]);
  expect([result.percentage.lower.y, result.percentage.upper.y]).toEqual([4.5,5.5]);
  expect([result.standard.lower.y, result.standard.upper.y]).toEqual([3,7]);
  expect(result.standardError.lower.y).toBeCloseTo(5 - 2 / Math.sqrt(3));
  expect(result.warnings.join('; ')).toMatch(/2D projection/);
});

test('area error bars, reversed categories and logarithmic ticks are actually painted', async ({ page }) => {
  await render(page, [{ ...bounds, type: 'chart', kind: 'area', categories: ['1', '2', '3'], series: [{ name: 'Area', values: [2, 4, 8], color: '087F73', error_bars: { kind: 'fixed_value', value: 0.5 }, trendline: { kind: 'linear' } }], options: { legend: 'right', primary_axis: { log_base: 2, min: 1, max: 16 }, category_axis: { reverse: true } } }]);
  const chart = page.locator('.slide-stage [data-core-preview]');
  await expect(chart).toHaveAttribute('data-core-preview', 'ready', { timeout: 20_000 });
  const result = await chart.locator('img').evaluate((image: HTMLImageElement) => {
    const svg = new DOMParser().parseFromString(decodeURIComponent(image.src.slice(image.src.indexOf(',') + 1)), 'image/svg+xml');
    return { errors: svg.querySelectorAll('line[stroke-width="1.5"]').length, labels: [...svg.querySelectorAll('title')].map(node => node.textContent), positions: [...svg.querySelectorAll('title')].filter(node => ['1','3'].includes(node.textContent ?? '')).map(node => { const values = node.closest('g[transform]')!.getAttribute('transform')!.match(/[-\d.]+/g)!.map(Number); return { text: node.textContent, x: values[0], y: values[1] }; }) };
  });
  expect(result.errors).toBe(9);
  expect(result.labels).toContain('16');
  const positions = result.positions;
  const categoryThree = positions.find((entry) => entry.text === '3')!;
  const categoryOne = positions.filter((entry) => entry.text === '1').sort((first, second) => second.y - first.y)[0];
  expect(categoryOne.x).toBeGreaterThan(categoryThree.x);
});

test('radar category reversal changes angular placement rather than ignoring the option', async ({ page }) => {
  await render(page, [{ ...bounds, type: 'chart', kind: 'radar', categories: ['A', 'B', 'C'], series: [{ name: 'Radar', values: [1, 2, 3], color: '087F73' }], options: { category_axis: { reverse: true } } }]);
  const chart = page.locator('.slide-stage .document-chart');
  const second = await chart.getByText('B', { exact: true }).boundingBox();
  const third = await chart.getByText('C', { exact: true }).boundingBox();
  expect(second!.x).toBeLessThan(third!.x);
});

test('effects, masks, tabs and stored field text are rendered without navigation or execution', async ({ page }) => {
  const image = (await sharp({ create: { width: 10, height: 10, channels: 4, background: '#087f73' } }).png().toBuffer()).toString('base64');
  const elements: Element[] = [
    { ...text, text: 'Stored\t<script>literal</script>', format: { paragraphs: [{ tabs: [{ position: 914400, alignment: 'left' }], runs: [{ text: 'Stored', field: { id: '{00000000-0000-0000-0000-000000000001}', kind: 'datetime1' } }, { text: '\t<script>literal</script>' }] }] }, visual: { text_warp: 'wave1', shadow: { color: '000000', opacity: 0.5, blur: 4, distance: 10, angle: 0 }, glow: { color: '00FF00', opacity: 0.25, radius: 8 }, soft_edge: 2, reflection: { blur: 3, distance: 4, start_opacity: 0.4, end_opacity: 0, end_position: 0.8 } } },
    { ...bounds, id: 'radial', x: 920, width: 180, height: 160, type: 'rect', fill: 'FF0000', visual: { gradient: { kind: 'radial', center: [0.3, 0.7], stops: [{ offset: 0, color: 'FF0000', opacity: 0.5 }, { offset: 1, color: '0000FF', opacity: 1 }] } } },
    ...(['ellipse', 'round_rect', 'diamond', 'hexagon'] as const).map((mask, index) => ({ ...bounds, id: mask, x: 80 + index * 200, y: 540, width: 100, height: 100, type: 'picture' as const, base64: image, mime_type: 'image/png' as const, alt: mask, crop: { left: 0.1, right: 0.1, top: 0, bottom: 0 }, visual: { picture_mask: mask } })),
  ];
  const errors = await render(page, elements);
  const content = page.locator('.slide-stage [data-element-id="content"]');
  await expect(content.locator('[data-field-kind="datetime1"]')).toHaveText('Stored');
  await expect(content.locator('script')).toHaveCount(0);
  expect((await content.locator('.document-paragraph').evaluate(pieces)).map(([line]) => Math.round(line.left))).toEqual([0, 96]);
  await expect(content.locator('.document-ink')).toHaveAttribute('title', /reflection-only blur/i);
  expect(await content.locator('.document-ink').evaluate((node) => getComputedStyle(node).filter)).toContain('drop-shadow');
  const radial = page.locator('.slide-stage [data-element-id="radial"]');
  await expect(radial.locator('radialGradient')).toHaveAttribute('cx', '0.3');
  await expect(radial.locator('stop').first()).toHaveAttribute('stop-opacity', '0.5');
  for (const mask of ['ellipse', 'round_rect', 'diamond', 'hexagon']) {
    const picture = page.locator(`.slide-stage [data-element-id="${mask}"] img`);
    expect(await picture.locator('..').evaluate((node) => getComputedStyle(node).clipPath)).not.toBe('none');
    await expect(picture).toHaveCSS('width', '125px');
  }
  expect(errors).toEqual([]);
});