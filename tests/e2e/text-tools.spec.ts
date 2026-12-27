import { test, expect, type Page } from '@playwright/test';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';

async function mountEditor(page: Page, mode: 'inline' | 'panel' | 'inspector' | 'padding' = 'inline', other: Record<string, unknown> = {}) {
  page.on('pageerror', (error) => console.error(error.message));
  page.on('requestfailed', (request) => console.error(request.url(), request.failure()));
  const clientUrl = `/@fs/${resolve('packages/client/index.mjs').replaceAll('\\', '/')}`;
  await page.route('**/__text-tools-test', (route) => route.fulfill({ contentType: 'text/html; charset=utf-8', body: `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Text controls test</title></head><body><div id="root"></div><script type="module">
    import RefreshRuntime from '/@react-refresh';
    RefreshRuntime.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => (type) => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    const editorModule = await fetch('/src/InlineEditor.tsx').then((response) => response.text());
    const mainModule = await fetch('/src/main.tsx').then((response) => response.text());
    const toolModule = await fetch('/src/Tool.tsx').then((response) => response.text());
    const { default: React } = await import(editorModule.split('"').find((url) => url.includes('/react.js?')));
    const { default: ReactDOM } = await import(mainModule.split('"').find((url) => url.includes('/react-dom_client.js?')));
    const Tooltip = await import(toolModule.split('"').find((url) => url.includes('react-tooltip.js?')));
    await import('/src/studio.css');
    const { InlineEditor } = await import('/src/InlineEditor.tsx');
    const mode = ${JSON.stringify(mode)};
    const { TextToolsPanel } = mode === 'panel' ? await import('/src/TextToolsPanel.tsx') : {};
    const { TextControls } = mode === 'inspector' || mode === 'padding' ? await import('/src/TextControls.tsx') : {};
    const { SlideSurface } = mode === 'padding' ? await import('/src/SlideSurface.tsx') : {};
    const { AislideClient } = await import(${JSON.stringify(clientUrl)});
    const client = new AislideClient(async (request) => {
      const response = await fetch('/api/core', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(request) });
      if (!response.ok) throw new Error(await response.text());
      return response.json();
    });
    const initial = { type: 'text', id: 'body', x: 60, y: 100, width: 600, height: 220, text: 'A😀日本B', font_size: 24, color: '112233', bold: false, format: { paragraphs: [{ runs: [{ text: 'A', style: { italic: true } }, { text: '😀日本', style: {} }, { text: 'B', style: { underline: true } }] }] }, ...${JSON.stringify(other)} };
    if (mode === 'panel') initial.format = { font_family: 'Arial' };
    const source = await client.createPresentation('text-tools-test');
    const log = [];
    async function sessionFor(element) {
      const deck = source.document.deck;
      deck.slides[0].elements = [element];
      return client.createDocument({ id: 'draft-test', deck });
    }
    const editingSession = await sessionFor(initial);
    const adapters = {
      onReplaceText: async (element, text) => {
        log.push({ op: 'replace', text });
        const session = await sessionFor(element);
        const doc = await session.replaceTextContent(session.document.deck.slides[0].id, { id: element.id, text });
        return doc.deck.slides[0].elements[0];
      },
      onFormatRange: async (element, start, end, style) => {
        log.push({ op: 'format', start, end, style });
        const session = await sessionFor(element);
        const doc = await session.formatText(session.document.deck.slides[0].id, { id: element.id, start, end, style });
        return doc.deck.slides[0].elements[0];
      },
    };
    function Harness() {
      const [committed, setCommitted] = React.useState(null);
      const [closed, setClosed] = React.useState(false);
      const [dirty, setDirty] = React.useState(false);
      const [documentSnapshot, setDocumentSnapshot] = React.useState(editingSession.document);
      const [liveSession, setLiveSession] = React.useState(editingSession);
      const [inspected, setInspected] = React.useState(initial);
      const [navigation, setNavigation] = React.useState(null);
      const [busy, setBusy] = React.useState(false);
      if (mode === 'padding') return React.createElement('main', { style: { maxWidth: '600px', margin: '16px' } },
        React.createElement(SlideSurface, { slide: { ...source.document.deck.slides[0], layout_id: null, hide_master_graphics: true, elements: [inspected] }, width: 720, height: 380, selected: 'body', onSelect: () => {}, onEdit: async element => { await sessionFor(element); setInspected(element); } }),
        React.createElement(TextControls, { element: inspected, onChange: setInspected, ...adapters }),
        React.createElement('output', { 'data-testid': 'inspected', hidden: true }, JSON.stringify(inspected)));
      if (mode === 'panel') return React.createElement('main', { style: { maxWidth: '380px' } },
        React.createElement(TextToolsPanel, { session: liveSession, onDocument: setDocumentSnapshot, onNavigate: (...args) => setNavigation(args), onBusy: setBusy, disabled: busy }),
        React.createElement('button', { onClick: () => { setLiveSession(source); setDocumentSnapshot(source.document); } }, 'Switch document'),
        React.createElement('button', { disabled: busy || !liveSession.canUndo, onClick: async () => setDocumentSnapshot(await liveSession.undo()) }, 'Undo AI test edit'),
        React.createElement('output', { 'data-testid': 'document' }, JSON.stringify(documentSnapshot)),
        React.createElement('output', { 'data-testid': 'navigation' }, JSON.stringify(navigation)),
        React.createElement('output', { 'data-testid': 'busy' }, String(busy)));
      if (mode === 'inspector') return React.createElement('main', { style: { maxWidth: '380px' } },
        React.createElement(TextControls, { element: inspected, onChange: setInspected, ...adapters }),
        React.createElement('output', { 'data-testid': 'inspected' }, JSON.stringify(inspected)));
      return React.createElement('main', {},
        !closed && React.createElement('div', { style: { position: 'relative', margin: '60px', width: '600px', height: '220px' } }, React.createElement(InlineEditor, {
          element: initial, onDraftChange: setDirty, ...adapters,
          onCommit: async (element) => { await sessionFor(element); setCommitted(element); },
          onCancel: () => setClosed(true),
        })),
        React.createElement('output', { 'data-testid': 'committed' }, JSON.stringify(committed)),
        React.createElement('output', { 'data-testid': 'calls' }, JSON.stringify(log)),
        React.createElement('output', { 'data-testid': 'dirty' }, String(dirty)),
        React.createElement('output', { 'data-testid': 'closed' }, String(closed)));
    }
    ReactDOM.createRoot(document.getElementById('root')).render(React.createElement(Tooltip.Provider, {}, React.createElement(Harness)));
  </script></body></html>` }));
  const initialized = page.waitForResponse(response => response.url().endsWith('/api/core') && response.request().postDataJSON()?.op === 'new_document');
  await page.goto('/__text-tools-test');
  expect((await initialized).ok()).toBe(true);
  await expect(page.getByRole('textbox', { name: mode === 'panel' ? 'Find text' : mode === 'inspector' || mode === 'padding' ? 'Text content' : 'Slide text editor', exact: true })).toBeVisible();
}

for (const [width, height] of [[600, 220], [240, 80]] as const) test(`the first padding of a shape leaves the other sides of its words where its form has them, ${width} by ${height}`, async ({ page }) => {
  await mountEditor(page, 'padding', { type: 'shape', preset: 'ellipse', width, height, rotation: 0, fill: 'E3EFEB', stroke: '087F73', stroke_width: 2, format: {} });
  const inspected = () => page.getByTestId('inspected').textContent().then(value => JSON.parse(value ?? '{}'));
  const field = (side: string) => page.getByRole('spinbutton', { name: `Text padding ${side}`, exact: true });
  const expectFields = async (value: (side: 'left' | 'right' | 'top' | 'bottom') => string) => { for (const side of ['left', 'right', 'top', 'bottom'] as const) await expect(field(side), side).toHaveValue(value(side)); };
  // The words of an ellipse stand in the largest rectangle of its proportions, which leaves (1 - √½) / 2 of each side.
  const [side, end] = [width, height].map((size) => size * (1 - Math.SQRT1_2) / 2);
  const padding = { left: side, right: side, top: 6, bottom: end };
  await expectFields(() => '');
  await field('top').fill('6');
  await expect.poll(async () => (await inspected()).format.padding?.top).toBe(6);
  // They are no whole pixels, and only the fields round them.
  const saved = (await inspected()).format.padding;
  for (const name of ['left', 'right', 'top', 'bottom'] as const) expect(saved[name], name).toBeCloseTo(padding[name], 6);
  await expectFields((name) => String(Math.round(padding[name] * 100) / 100));
  for (const name of ['left', 'right', 'top', 'bottom']) expect(await field(name).evaluate((input: HTMLInputElement) => input.checkValidity()), name).toBe(true);
  const words = page.locator('[data-element-id="body"] .slide-text');
  await expect(words).toHaveCSS('padding-top', '6px');
  expect(parseFloat(await words.evaluate((node) => getComputedStyle(node).paddingLeft))).toBeCloseTo(side, 1);
  await page.getByRole('button', { name: 'Use default text padding', exact: true }).click();
  await expect.poll(async () => (await inspected()).format.padding).toBeNull();
  await expectFields(() => '');
});

test('a text of a presentation from PowerPoint takes changes although its sizes are no whole pixels', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled();
  // 14 points, and the padding that PowerPoint gives every text.
  const format = { padding: { left: 9.6, right: 9.6, top: 4.8, bottom: 4.8 } };
  const element = { type: 'shape', id: 'note', preset: 'rect', x: 80, y: 120, width: 480, height: 160, rotation: 12.5, fill: 'E3EFEB', stroke: '087F73', stroke_width: 4 / 3, text: 'Synthetic note', font_size: 56 / 3, color: '112233', bold: false, format };
  const deck = { version: 1, title: 'Synthetic sizes in points', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Note', background: 'FFFFFF', notes: '', elements: [element] }] };
  const response = await page.request.post('/api/core', { headers: { Origin: new URL(page.url()).origin }, data: { op: 'export', deck } });
  expect(response.ok()).toBe(true);
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles({ name: 'points.pptx', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', buffer: Buffer.from((await response.json()).base64, 'base64') });
  const shape = page.locator('.slide-stage [data-element-id]').filter({ hasText: 'Synthetic note' });
  await shape.getByRole('button', { name: /^Edit / }).click();
  await expect(page.getByRole('spinbutton', { name: 'Text padding left', exact: true })).toHaveValue('9.6');
  await page.getByRole('textbox', { name: 'Text content', exact: true }).fill('Changed note');
  await page.getByRole('button', { name: 'Apply changes', exact: true }).click();
  await expect(page.locator('.slide-stage')).toContainText('Changed note');
});

test('text padding controls agree with slide display and inline editing at desktop and mobile widths', async ({ page }) => {
  await mountEditor(page, 'padding');
  for (const [side, value] of Object.entries({ left: 24, right: 32, top: 16, bottom: 20 })) await page.getByRole('spinbutton', { name: `Text padding ${side}`, exact: true }).fill(String(value));
  const inspected = () => page.getByTestId('inspected').textContent().then(value => JSON.parse(value ?? '{}'));
  await expect.poll(async () => (await inspected()).format.padding).toEqual({ left: 24, right: 32, top: 16, bottom: 20 });
  const leftPadding = page.getByRole('spinbutton', { name: 'Text padding left', exact: true });
  await leftPadding.fill('');
  await expect(leftPadding).toHaveValue('');
  expect((await inspected()).format.padding.left).toBe(24);
  await leftPadding.fill('24');
  await leftPadding.blur();
  const display = page.locator('[data-element-id="body"] .slide-text');
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 960 });
    await page.evaluate(() => document.fonts.ready);
    await expect(display).toHaveCSS('padding-left', '24px');
    await expect(display).toHaveCSS('padding-right', '32px');
    await expect(display).toHaveCSS('padding-top', '16px');
    await expect(display).toHaveCSS('padding-bottom', '20px');
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.screenshot({ path: `.artifacts/semantic-authoring-20260927/padding-studio-${width}.png`, fullPage: true });
  }
  await page.getByRole('button', { name: 'Edit body', exact: true }).dblclick();
  const editor = page.getByRole('textbox', { name: 'Slide text editor', exact: true });
  await expect(editor).toHaveCSS('padding-left', '24px');
  await expect(editor).toHaveCSS('padding-top', '16px');
  await editor.fill('A😀日本B changed');
  await page.getByRole('button', { name: 'Apply on-slide edit', exact: true }).click();
  await expect.poll(async () => (await inspected()).text).toBe('A😀日本B changed');
  expect((await inspected()).font_size).toBe(24);
  expect((await inspected()).format.padding).toEqual({ left: 24, right: 32, top: 16, bottom: 20 });
  await page.getByRole('button', { name: 'Use default text padding', exact: true }).click();
  await expect.poll(async () => (await inspected()).format.padding).toBeNull();
});

for (const task of ['proofread', 'translate'] as const) test(`G04 local AI ${task} bounded-fixture review apply cancel and Undo`, async ({ page }) => {
  await mountEditor(page, 'panel');
  const before = JSON.parse(await page.getByTestId('document').innerText());
  let hold = false;
  let started = () => {};
  let release = () => {};
  let entered = new Promise<void>(resolve => { started = resolve; });
  const held = new Promise<void>(resolve => { release = resolve; });
  const proposed = task === 'proofread' ? 'A😀日本B corrected' : 'これは翻訳の固定テスト応答です。';
  await page.route('**/api/core', async route => {
    const request = route.request().postDataJSON();
    if (request.op !== 'text_assist') return route.continue();
    expect(request.input.task).toBe(task);
    if (hold) { started(); await held; }
    const hash = createHash('sha256').update(request.input.text).digest('hex');
    await route.fulfill({ json: { candidate: { text: proposed, source_sha256: hash }, provenance: { mode: 'model', model: 'bounded-test-fixture-not-ai', source_sha256: hash, remote: false, elapsed_ms: 1, verified: false, attempts: 1 } } });
  });
  await page.getByRole('tab', { name: 'Local AI', exact: true }).click();
  await page.getByLabel('AI task', { exact: true }).selectOption(task);
  if (task === 'translate') await page.getByLabel('AI target language', { exact: true }).fill('ja-JP');
  await page.getByRole('button', { name: 'Generate text candidate', exact: true }).click();
  const review = page.getByRole('region', { name: 'AI text review' });
  await expect(review).toBeVisible();
  expect(JSON.parse(await page.getByTestId('document').innerText()).hash).toBe(before.hash);
  await expect(review.locator('ins')).toHaveText(proposed);
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 960 });
    await page.getByTestId('document').evaluate(element => { element.setAttribute('hidden', ''); });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await review.screenshot({ path: `.artifacts/local-ai-${task}-${width}.png` });
  }
  await page.getByRole('button', { name: 'Apply AI text', exact: true }).click();
  await expect.poll(async () => JSON.parse(await page.getByTestId('document').textContent() ?? '{}').deck.slides[0].elements[0].text).toBe(proposed);
  await page.getByRole('button', { name: 'Undo AI test edit', exact: true }).click();
  await expect.poll(async () => JSON.parse(await page.getByTestId('document').textContent() ?? '{}').hash).toBe(before.hash);
  hold = true;
  entered = new Promise<void>(resolve => { started = resolve; });
  await page.getByRole('button', { name: 'Generate text candidate', exact: true }).click();
  await entered;
  await page.getByRole('button', { name: 'Cancel local AI', exact: true }).click();
  release();
  await expect(page.getByRole('button', { name: 'Generate text candidate', exact: true })).toBeEnabled();
  await expect(review).toHaveCount(0);
  expect(JSON.parse(await page.getByTestId('document').textContent() ?? '{}').hash).toBe(before.hash);
  await expect(page.getByRole('button', { name: 'Undo AI test edit', exact: true })).toBeDisabled();
});

test('inline selection formats Unicode scalars and preserves neighboring rich runs', async ({ page }) => {
  await mountEditor(page);
  const editor = page.getByRole('textbox', { name: 'Slide text editor' });
  await editor.focus();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.getByRole('button', { name: 'Bold', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeEnabled();
  await page.getByRole('button', { name: 'Apply on-slide edit' }).click();
  await expect(page.getByTestId('closed')).toHaveText('true');
  const result = JSON.parse(await page.getByTestId('committed').innerText());
  expect(result.text).toBe('A😀日本B');
  expect(result.format.paragraphs[0].runs).toEqual([
    { text: 'A', style: { italic: true } },
    { text: '😀日本', style: { bold: true } },
    { text: 'B', style: { underline: true } },
  ]);
  expect(JSON.parse(await page.getByTestId('calls').innerText())).toEqual([{ op: 'format', start: 1, end: 4, style: { bold: true } }]);
});

test('text tools search navigates and replaces selected matches through the session', async ({ page }) => {
  await mountEditor(page, 'panel');
  await page.getByRole('textbox', { name: 'Find text', exact: true }).fill('日本');
  await page.getByRole('button', { name: 'Find', exact: true }).click();
  await expect(page.getByRole('checkbox', { name: 'Select match 1' })).toBeVisible();
  await page.getByRole('button', { name: 'Go to match 1' }).click();
  expect(JSON.parse(await page.getByTestId('navigation').innerText()).slice(0, 2)).toEqual([0, 'body']);
  await page.getByRole('checkbox', { name: 'Select match 1' }).check();
  await page.getByRole('textbox', { name: 'Replace with', exact: true }).fill('東京😀');
  await page.getByRole('button', { name: 'Replace selected', exact: true }).click();
  await expect(page.getByTestId('busy')).toHaveText('false');
  await expect.poll(async () => JSON.parse(await page.getByTestId('document').innerText()).deck.slides[0].elements[0].text).toBe('A😀東京😀B');
  await expect(page.getByRole('checkbox', { name: 'Select match 1' })).toHaveCount(0);
});

test('inspector flushes rich text explicitly before changing paragraph settings', async ({ page }) => {
  await mountEditor(page, 'inspector');
  await page.getByRole('textbox', { name: 'Text content', exact: true }).fill('A😀日本B\nSecond');
  expect(JSON.parse(await page.getByTestId('inspected').innerText()).text).toBe('A😀日本B');
  await page.getByRole('button', { name: 'Apply text content', exact: true }).click();
  await expect.poll(async () => JSON.parse(await page.getByTestId('inspected').innerText()).text).toBe('A😀日本B\nSecond');
  await page.getByRole('combobox', { name: 'Paragraph', exact: true }).selectOption({ value: '1' });
  await page.getByRole('combobox', { name: 'Paragraph list', exact: true }).selectOption('numbered');
  await page.getByRole('spinbutton', { name: 'Number start', exact: true }).fill('4');
  await page.getByRole('spinbutton', { name: 'Line spacing', exact: true }).fill('120');
  const result = JSON.parse(await page.getByTestId('inspected').innerText());
  expect(result.format.paragraphs[0].bullet).toBeUndefined();
  expect(result.format.paragraphs[1]).toMatchObject({ bullet: 'numbered', number_start: 4, line_spacing: { kind: 'percent', value: 120000 } });
});

test('inline formatting flushes once, retains a blurred selection, and applies every run control', async ({ page }) => {
  await mountEditor(page);
  const requests: string[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/api/core')) requests.push(request.postDataJSON().op); });
  const editor = page.getByRole('textbox', { name: 'Slide text editor' });
  await editor.fill('A😀日本B!');
  expect(requests).toEqual([]);
  await editor.press('Home');
  await editor.press('ArrowRight');
  for (let index = 0; index < 3; index++) await editor.press('Shift+ArrowRight');
  for (const name of ['Italic', 'Underline', 'Superscript', 'Subscript']) {
    await page.getByRole('button', { name, exact: true }).click();
    await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeEnabled();
  }
  await page.getByRole('spinbutton', { name: 'Selection font size' }).fill('36');
  await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeEnabled();
  for (const [label, value] of [['Selection color', '#aa1122'], ['Selection highlight', '#ffee33']]) {
    await page.getByLabel(label, { exact: true }).fill(value);
    await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeEnabled();
  }
  await page.getByRole('button', { name: 'Apply on-slide edit' }).click();
  await expect(page.getByTestId('closed')).toHaveText('true');
  const result = JSON.parse(await page.getByTestId('committed').innerText());
  expect(result.text).toBe('A😀日本B!');
  expect(result.format.paragraphs[0].runs.find((run: { text: string }) => run.text === '😀日本').style).toMatchObject({ italic: true, underline: true, baseline: -25000, font_size: 36, color: 'AA1122', highlight: 'FFEE33' });
  expect(requests.filter((operation) => operation === 'replace_text_content')).toHaveLength(1);
});

test('inline IME and pending formatting block competing commit and cancellation', async ({ page }) => {
  await mountEditor(page);
  const editor = page.getByRole('textbox', { name: 'Slide text editor' });
  await editor.dispatchEvent('compositionstart');
  await editor.press('Control+Enter');
  await editor.press('Escape');
  await expect(page.getByTestId('closed')).toHaveText('false');
  await editor.dispatchEvent('compositionend');
  await editor.press('Control+a');
  let release = () => {};
  let entered = () => {};
  const held = new Promise<void>((resolve) => { release = resolve; });
  const started = new Promise<void>((resolve) => { entered = resolve; });
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op === 'format_text') { entered(); await held; }
    await route.continue();
  });
  try {
    await page.getByRole('button', { name: 'Bold', exact: true }).click();
    await started;
    await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeDisabled();
    await expect(page.getByRole('button', { name: 'Cancel on-slide edit' })).toBeDisabled();
    await page.locator('.inline-editor').dispatchEvent('keydown', { key: 'Escape', bubbles: true });
    await page.locator('.inline-editor').dispatchEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true });
    await expect(page.getByTestId('closed')).toHaveText('false');
  } finally { release(); }
  await expect(page.getByRole('button', { name: 'Apply on-slide edit' })).toBeEnabled();
  await editor.press('Control+Enter');
  await expect(page.getByTestId('closed')).toHaveText('true');
});

test('failed inline preparation preserves the typed draft for retry or Escape', async ({ page }) => {
  await mountEditor(page);
  const editor = page.getByRole('textbox', { name: 'Slide text editor' });
  await editor.fill('A😀日本B changed');
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op === 'replace_text_content') await route.fulfill({ status: 409, json: { error: 'Synthetic text conflict' } });
    else await route.continue();
  });
  await editor.press('Control+Enter');
  await expect(page.getByRole('alert')).toContainText('Synthetic text conflict');
  await expect(editor).toHaveValue('A😀日本B changed');
  await expect(page.getByTestId('closed')).toHaveText('false');
  await editor.press('Escape');
  await expect(page.getByTestId('closed')).toHaveText('true');
  await expect(page.getByTestId('committed')).toHaveText('null');
});

test('search options invalidate old matches and font replacement commits through the session', async ({ page }) => {
  await mountEditor(page, 'panel');
  await page.getByRole('textbox', { name: 'Find text', exact: true }).fill('日本');
  await page.getByRole('button', { name: 'Find', exact: true }).click();
  await expect(page.getByRole('checkbox', { name: 'Select match 1' })).toBeVisible();
  await page.getByRole('checkbox', { name: 'Match case' }).check();
  await expect(page.getByRole('checkbox', { name: 'Select match 1' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Replace all', exact: true })).toBeDisabled();
  await page.getByRole('textbox', { name: 'From font', exact: true }).fill('Arial');
  await page.getByRole('textbox', { name: 'To font', exact: true }).fill('Georgia');
  await page.getByRole('button', { name: 'Replace font', exact: true }).click();
  await expect.poll(async () => JSON.parse(await page.getByTestId('document').innerText()).deck.slides[0].elements[0].format.font_family).toBe('Georgia');
});

test('a font replacement says whether it changed anything and which texts keep their font', async ({ page }) => {
  await mountEditor(page, 'panel');
  const said = (index: number) => `PowerPoint gave the text of Formula ${index + 1} on slide 1 formatting that AISlide cannot write anew, so it keeps the font Arial; change it in PowerPoint`;
  let kept = 0;
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op !== 'replace_font') return route.fallback();
    const response = await route.fetch();
    const render_warnings = Array.from({ length: kept }, (_, index) => ({ code: 'FONT_TEXT_KEPT', page_index: 0, element_id: `Formula ${index + 1}`, scope: 'slide', message: said(index) }));
    await route.fulfill({ response, json: { ...await response.json(), render_warnings } });
  });
  const status = page.locator('#text-find-view > [role=status]');
  const texts = page.getByRole('region', { name: 'Texts that keep their font', exact: true }).getByRole('listitem');
  const replace = async (from: string, to: string) => {
    await page.getByRole('textbox', { name: 'From font', exact: true }).fill(from);
    await page.getByRole('textbox', { name: 'To font', exact: true }).fill(to);
    await page.getByRole('button', { name: 'Replace font', exact: true }).click();
  };
  await replace('arial', 'Verdana');
  await expect(status).toHaveText('No font was replaced: no text, master, layout or theme has a font named exactly "arial".');
  await expect(texts).toHaveCount(0);
  kept = 1;
  await replace('arial', 'Verdana');
  await expect(status).toHaveText('No font was replaced. Texts formatted in PowerPoint that keep their font: 1.');
  await expect(texts).toHaveText([said(0)]);
  // The core names 256 at most.
  kept = 256;
  await replace('Arial', 'Verdana');
  await expect(status).toHaveText('Font replacement applied. Texts formatted in PowerPoint that keep their font: at least 256.');
  await expect(texts).toHaveCount(257);
  await expect(texts.last()).toHaveText('There may be more.');
  kept = 0;
  await replace('Verdana', 'Georgia');
  await expect(status).toHaveText('Font replacement applied.');
  await expect(texts).toHaveCount(0);
});

test('inspector whole-text formatting updates rich runs rather than only their frame default', async ({ page }) => {
  await mountEditor(page, 'inspector');
  await page.getByRole('button', { name: 'Bold', exact: true }).click();
  await expect.poll(async () => JSON.parse(await page.getByTestId('inspected').innerText()).format.paragraphs[0].runs.every((run: { style: { bold?: boolean } }) => run.style.bold)).toBe(true);
});

test('inline formatting remains reachable at the narrow viewport edge', async ({ page }, testInfo) => {
  await mountEditor(page);
  await testInfo.attach('inline-desktop', { body: await page.screenshot({ path: '.artifacts/text-tools-desktop.png' }), contentType: 'image/png' });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator('.inline-editor').evaluate((form) => {
    Object.assign(form.parentElement!.style, { position: 'fixed', left: '290px', top: '20px', width: '90px', height: '180px', margin: '0' });
    window.dispatchEvent(new Event('resize'));
  });
  const controls = page.locator('.inline-rich-tools');
  await expect(controls).toBeVisible();
  await expect.poll(async () => { const bounds = (await controls.boundingBox())!; return bounds.x >= 0 && bounds.x + bounds.width <= 390; }).toBe(true);
  const toolbar = (await controls.boundingBox())!;
  const actions = (await page.locator('.inline-edit-actions').boundingBox())!;
  expect(toolbar.y >= actions.y + actions.height || toolbar.y + toolbar.height <= actions.y || toolbar.x >= actions.x + actions.width || toolbar.x + toolbar.width <= actions.x).toBe(true);
  await testInfo.attach('inline-narrow', { body: await page.screenshot({ path: '.artifacts/text-tools-narrow.png' }), contentType: 'image/png' });
});

test('switching sessions during search discards results and releases the panel', async ({ page }) => {
  await mountEditor(page, 'panel');
  let release = () => {};
  let entered = () => {};
  const held = new Promise<void>((resolve) => { release = resolve; });
  const started = new Promise<void>((resolve) => { entered = resolve; });
  await page.route('**/api/core', async (route) => {
    if (route.request().postDataJSON().op === 'search_text') { entered(); await held; }
    await route.continue();
  });
  await page.getByRole('textbox', { name: 'Find text', exact: true }).fill('日本');
  try {
    await page.getByRole('button', { name: 'Find', exact: true }).click();
    await started;
    await page.getByRole('button', { name: 'Switch document', exact: true }).click();
  } finally { release(); }
  await expect(page.getByRole('button', { name: 'Find', exact: true })).toBeEnabled();
  await expect(page.getByRole('checkbox', { name: 'Select match 1' })).toHaveCount(0);
});