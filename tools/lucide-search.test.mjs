import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import * as lucideExports from 'lucide-react';
import { searchLucideIcons, resolveLucideIcon, nearLucideNames, lucideNameFinder, lucideConcepts } from './lucide-search.mjs';

const metadata = JSON.parse(await readFile(new URL('../apps/studio/src/lucide-categories.json', import.meta.url), 'utf8'));
const entries = Object.entries(metadata.icons);
const names = (results) => results.map(([name]) => name);
const entry = (name, tags = [], categories = []) => [name, { tags, categories }];

test('canonical queries normalize kebab, snake, PascalCase and camelCase', () => {
  const expected = names(searchLucideIcons(entries, 'list checks'));
  assert.equal(expected[0], 'ListChecks');
  for (const query of ['list-checks', 'ListChecks', 'listChecks', 'list_checks', ' LIST_CHECKS ', 'list\nchecks']) {
    assert.deepEqual(names(searchLucideIcons(entries, query)), expected, query);
  }
  assert.equal(names(searchLucideIcons(entries, 'message-square'))[0], 'MessageSquare');
});

test('review19 official names containing digits and single-letter boundaries rank first', () => {
  for (const [name, query] of [['Building2', 'building-2'], ['Heading1', 'heading-1'], ['Table2', 'table-2'], ['Grid2x2', 'grid-2x2'], ['ArrowDownAZ', 'arrow-down-a-z'], ['Clock12', 'clock-12']]) {
    for (const candidate of [query, query.replaceAll('-', '_'), query.replaceAll('-', ' ')]) {
      assert.equal(names(searchLucideIcons(entries, candidate))[0], name, candidate);
    }
  }
});

test('review19 every installed official Lucide name leads its canonical search', async () => {
  const library = createRequire(import.meta.url).resolve('lucide-react');
  const directory = new URL('../esm/icons/', pathToFileURL(library));
  const official = [];
  for (const filename of await readdir(directory)) {
    if (!filename.endsWith('.mjs') || filename === 'index.mjs') continue;
    const icon = await import(new URL(filename, directory).href);
    if (icon.__iconData) official.push({ name: icon.default.render.displayName, query: icon.__iconData.name });
  }
  assert.equal(official.length, entries.length);
  const misses = official.filter(({ name, query }) => names(searchLucideIcons(entries, query))[0] !== name);
  assert.deepEqual(misses, []);
});

test('Lock, Eye and Table lead real catalog searches without cross-boundary infixes', () => {
  const locks = names(searchLucideIcons(entries, 'lock'));
  assert.equal(locks[0], 'Lock');
  assert.equal(locks.some((name) => name.startsWith('AlarmClock')), false);
  const eyes = names(searchLucideIcons(entries, 'eye'));
  assert.equal(eyes[0], 'Eye');
  assert.equal(eyes.includes('BadgeJapaneseYen'), false);
  const tables = names(searchLucideIcons(entries, 'table'));
  assert.equal(tables[0], 'Table');
  assert.equal(tables.includes('Carrot'), false);
});

test('name, tag and category tokens match whole words or prefixes, never infixes', () => {
  const candidates = [entry('AlarmClock'), entry('BadgeJapaneseYen'), entry('Carrot', ['vegetable']), entry('Circle', [], ['stable'])];
  for (const query of ['lock', 'eye', 'table']) {
    assert.deepEqual(searchLucideIcons(candidates, query), [], query);
  }
  assert.deepEqual(names(searchLucideIcons(candidates, 'clock')), ['AlarmClock']);
  assert.deepEqual(names(searchLucideIcons(candidates, 'veg')), ['Carrot']);
  assert.deepEqual(names(searchLucideIcons(candidates, 'sta')), ['Circle']);
});

test('ranking prefers canonical name, name words, name prefix, metadata words, then word prefix', () => {
  const candidates = [
    entry('Alarm', ['locksmith']),
    entry('Badge', ['lock']),
    entry('Circle', [], ['lock']),
    entry('DoorLock'),
    entry('Lockbox'),
    entry('LockOpen'),
    entry('Lock'),
    entry('DoorLockbox'),
  ];
  assert.deepEqual(names(searchLucideIcons(candidates, 'lock')), [
    'Lock', 'DoorLock', 'LockOpen', 'Lockbox', 'Badge', 'Circle', 'Alarm', 'DoorLockbox',
  ]);
});

test('multiline queries require every word across name, tags and categories', () => {
  const candidates = [
    entry('MessageSquare', ['chat', 'team work'], ['communication']),
    entry('MessageCircle', ['chat'], ['communication']),
    entry('Square', ['shape']),
  ];
  assert.deepEqual(names(searchLucideIcons(candidates, 'square\nmessage')), ['MessageSquare']);
  assert.deepEqual(names(searchLucideIcons(candidates, 'message\nteam\tcomm')), ['MessageSquare']);
  assert.deepEqual(searchLucideIcons(candidates, 'message\nmissing'), []);
  assert.deepEqual(searchLucideIcons(candidates, 'square\nmessage\nmissing'), []);
});

test('acronyms and punctuation create word boundaries without losing Unicode metadata', () => {
  const candidates = [entry('XMLFile', ['read-only', 'team_work', 'caf\u00e9'], ['file-management'])];
  for (const query of ['xml-file', 'xmlFile', 'XMLFile', 'read only', 'team\nwork', 'file management', 'caf\u00e9']) {
    assert.deepEqual(searchLucideIcons(candidates, query), candidates, query);
  }
  assert.deepEqual(searchLucideIcons(candidates, 'ile'), []);
  assert.deepEqual(searchLucideIcons(candidates, 'caf\u00e9\nmissing'), []);
});

test('official tags and categories remain searchable', () => {
  const database = entries.find(([name]) => name === 'Database');
  assert.ok(database);
  assert.ok(database[1].tags.length > 0);
  for (const query of [...database[1].tags, ...database[1].categories]) {
    assert.ok(names(searchLucideIcons(entries, query)).includes('Database'), query);
  }
  const development = entries.filter(([, value]) => value.categories.includes('development'));
  assert.ok(names(searchLucideIcons(development, 'database')).includes('Database'));
  assert.ok(searchLucideIcons(development, '').every((result) => development.includes(result)));
});

test('empty queries are alphabetical and do not mutate, duplicate or truncate canonical metadata', async () => {
  const installed = JSON.parse(await readFile(new URL('../node_modules/lucide-react/package.json', import.meta.url), 'utf8'));
  assert.equal(installed.version, '1.43.0');
  assert.equal(metadata.version, installed.version);
  assert.deepEqual(names(entries).sort(), Object.keys(lucideExports.icons).sort());
  const candidates = Object.freeze(entries.toReversed().map(([name, value]) => Object.freeze([
    name, Object.freeze({ tags: Object.freeze([...value.tags]), categories: Object.freeze([...value.categories]) }),
  ])));
  const before = JSON.stringify(candidates);
  const expected = Object.keys(lucideExports.icons).sort();
  for (const query of [undefined, null, '', ' \n\t ', '---___']) {
    const results = searchLucideIcons(candidates, query);
    assert.deepEqual(names(results), expected);
    assert.equal(results.length, candidates.length);
    assert.ok(results.every((result) => candidates.includes(result)));
  }
  searchLucideIcons(candidates, 'lock');
  assert.equal(JSON.stringify(candidates), before);
});

test('equal relevance has deterministic canonical ordering across pagination boundaries', () => {
  const candidates = Array.from({ length: 55 }, (_, index) => entry(`Item${String(index).padStart(2, '0')}`, ['shared']));
  const results = searchLucideIcons(candidates.toReversed(), 'shared');
  assert.deepEqual(names(results), names(candidates));
  const pages = [results.slice(0, 20), results.slice(20, 40), results.slice(40, 60)];
  assert.deepEqual(names(pages.flat()), names(candidates));
  assert.deepEqual(searchLucideIcons(candidates, 'shared'), results);
});

test('canonical lookup returns the exact installed component', () => {
  for (const [name, component] of Object.entries(lucideExports.icons)) {
    assert.deepEqual(resolveLucideIcon(lucideExports, name), { name, component });
  }
});

test('real History and Fingerprint exports resolve by canonical component identity', () => {
  for (const [alias, canonical] of [['History', 'RotateCcwClock'], ['Fingerprint', 'FingerprintPattern']]) {
    assert.equal(Object.hasOwn(lucideExports.icons, alias), false);
    assert.equal(lucideExports[alias], lucideExports.icons[canonical]);
    const resolved = resolveLucideIcon(lucideExports, alias, lucideExports.icons);
    assert.deepEqual(resolved, { name: canonical, component: lucideExports.icons[canonical] });
  }
});

test('every real alias resolves without adding duplicate canonical icons', () => {
  const canonical = new Map(Object.entries(lucideExports.icons).map(([name, component]) => [component, name]));
  const before = Object.keys(lucideExports.icons);
  let aliasCount = 0;
  for (const [name, component] of Object.entries(lucideExports)) {
    if (Object.hasOwn(lucideExports.icons, name) || !canonical.has(component)) continue;
    aliasCount += 1;
    assert.deepEqual(resolveLucideIcon(lucideExports, name), { name: canonical.get(component), component });
  }
  assert.ok(aliasCount > 0);
  assert.deepEqual(Object.keys(lucideExports.icons), before);
  assert.equal(searchLucideIcons(entries, '').length, before.length);
});

test('lookup rejects helpers, missing exports, inherited names and invented aliases', () => {
  for (const name of ['Icon', 'createLucideIcon', 'icons', 'default', 'toString', 'constructor', '__proto__', 'MissingIcon', 'history']) {
    assert.equal(resolveLucideIcon(lucideExports, name), undefined, name);
  }
  assert.equal(resolveLucideIcon({ icons: lucideExports.icons }, 'History'), undefined);
  assert.equal(resolveLucideIcon({ icons: lucideExports.icons }, 'Fingerprint'), undefined);
  assert.equal(resolveLucideIcon(Object.create(lucideExports), 'History', lucideExports.icons), undefined);
  const unrelated = { ...lucideExports.icons.Lock };
  assert.equal(resolveLucideIcon({ icons: lucideExports.icons, Impostor: unrelated }, 'Impostor'), undefined);
  assert.equal(resolveLucideIcon({ icons: lucideExports.icons, Helper() {} }, 'Helper'), undefined);
});

// What business and technical slides talk about, in the words an AI client searches with: the icon that has to come first, and the Japanese
// word, which has to find the same icons.
const concepts = [
  ['security', 'ShieldCheck', 'セキュリティ'], ['identity', 'IdCard', '本人確認'], ['cost', 'Coins', 'コスト'], ['speed', 'Zap', '速度'], ['growth', 'TrendingUp', '成長'],
  ['risk', 'TriangleAlert', 'リスク'], ['approval', 'BadgeCheck', '承認'], ['schedule', 'CalendarCheck', 'スケジュール'], ['team', 'UsersRound', 'チーム'], ['customer', 'UserRound', '顧客'],
  ['partner', 'Handshake', 'パートナー'], ['data', 'Database', 'データ'], ['integration', 'Blocks', '連携'], ['automation', 'RobotArm', '自動化'], ['monitoring', 'Activity', '監視'],
  ['incident', 'Siren', '障害'], ['backup', 'CloudBackup', 'バックアップ'], ['migration', 'ArrowRightLeft', '移行'], ['compliance', 'Scale', 'コンプライアンス'], ['training', 'GraduationCap', '研修'],
  ['support', 'Headset', 'サポート'], ['contract', 'FilePenLine', '契約'], ['search', 'Search', '検索'], ['mail', 'Mail', 'メール'], ['meeting', 'Presentation', '会議'],
  ['mobile', 'Smartphone', 'モバイル'], ['cloud', 'Cloud', 'クラウド'], ['network', 'Network', 'ネットワーク'], ['database', 'Database', 'データベース'], ['AI', 'BrainCircuit', '人工知能'],
  ['performance', 'Gauge', '性能'], ['quality', 'Award', '品質'], ['strategy', 'Compass', '戦略'], ['goal', 'Goal', '目標'], ['innovation', 'Lightbulb', 'イノベーション'],
  ['decision', 'Signpost', '意思決定'], ['process', 'Workflow', 'プロセス'], ['deployment', 'Rocket', '展開'], ['development', 'CodeXml', '開発'], ['testing', 'FlaskConical', 'テスト'],
  ['document', 'FileText', '文書'], ['knowledge', 'Library', '知識'], ['communication', 'MessagesSquare', 'コミュニケーション'], ['efficiency', 'Timer', '効率'], ['revenue', 'ChartColumnIncreasing', '売上'],
  ['budget', 'Wallet', '予算'], ['investment', 'HandCoins', '投資'], ['market', 'Store', '市場'], ['product', 'Package', '製品'], ['project', 'FolderKanban', 'プロジェクト'],
  ['plan', 'ClipboardList', '計画'], ['governance', 'Landmark', 'ガバナンス'], ['audit', 'SearchCheck', '監査'], ['policy', 'ScrollText', '方針'], ['privacy', 'UserLock', 'プライバシー'],
  ['access', 'KeyRound', 'アクセス'], ['recovery', 'RotateCcw', '復旧'], ['infrastructure', 'Server', 'インフラ'], ['report', 'FileChartColumn', '報告'], ['global', 'Globe', 'グローバル'],
];

test('sixty concepts of business and technical slides find a fitting icon first, in English and in Japanese', () => {
  assert.equal(new Set(concepts.map(([english]) => english)).size, 60);
  for (const [english, first, japanese] of concepts) {
    const found = names(searchLucideIcons(entries, english));
    assert.equal(found[0], first, english);
    assert.deepEqual(names(searchLucideIcons(entries, japanese)), found, japanese);
  }
});

test('every concept names icons of the installed library, and each of its words finds them first and in that order', () => {
  for (const [word, { word: english, icons }] of lucideConcepts) {
    assert.deepEqual(icons.filter((name) => !Object.hasOwn(lucideExports.icons, name)), [], word);
    const found = names(searchLucideIcons(entries, word));
    assert.ok(found.length > 0, word);
    // Only an icon that has the word itself for its name comes before them ("goal").
    assert.deepEqual(found.filter((name) => name.toLowerCase() !== english).slice(0, icons.length), icons, word);
  }
});

test('plurals, other writings and words written together find the concepts in them', () => {
  const first = (query, count = 1) => names(searchLucideIcons(entries, query)).slice(0, count);
  assert.deepEqual(first('risks'), ['TriangleAlert']);
  assert.deepEqual(first('Policies'), ['ScrollText']);
  assert.deepEqual(first('ｾｷｭﾘﾃｨ'), ['ShieldCheck']);
  assert.deepEqual(first('users'), ['Users'], 'the icon of that name leads');
  assert.deepEqual(first('クラウド移行'), ['CloudUpload'], 'an icon that fits both concepts');
  // No icon fits both: each listed concept gives its best one.
  assert.deepEqual(first('customer support', 2), ['UserRound', 'Headset']);
  assert.deepEqual(first('顧客サポート', 2), ['UserRound', 'Headset']);
  assert.deepEqual(first('コスト削減'), ['Coins']);
  // A word that merely contains or starts with a listed one finds nothing.
  for (const query of ['自動車', 'あいう', 'secured-by-nobody', 'message missing']) assert.deepEqual(first(query), [], query);
});

test('near names lead from a wrong name to at most five icons of the library', () => {
  const near = (name) => nearLucideNames(entries, name);
  assert.deepEqual(near('secure-shield'), ['ShieldCheck', 'Shield', 'ShieldCog', 'ShieldHalf', 'ShieldKeyhole']);
  assert.equal(near('databse')[0], 'Database', 'a misspelled word is cut until it finds something');
  assert.equal(near('user-group-solid')[0], 'UserGroup', 'a word of another library is left out');
  assert.ok(near('fa-cloud-arrow-up').includes('CloudUpload'));
  assert.equal(near('qr-scan')[0], 'ScanQrCode', 'a short word of the library counts');
  for (const name of ['secure-shield', 'databse', 'x', 'gear', 'セキュリティ']) {
    const found = near(name);
    assert.ok(found.length <= 5 && new Set(found).size === found.length, name);
    assert.ok(found.every((icon) => Object.hasOwn(lucideExports.icons, icon)), name);
  }
  for (const name of ['qqqq', 'fa', '--']) assert.deepEqual(near(name), [], name);
});

test('the name finder takes every spelling and earlier name of an icon and nothing else', () => {
  const find = lucideNameFinder(lucideExports);
  for (const name of ['shield-check', 'shield_check', 'ShieldCheck', 'shieldCheck', 'Shield Check', 'SHIELD-CHECK', 'LucideShieldCheck', 'ShieldCheckIcon']) assert.equal(find(name), 'ShieldCheck', name);
  assert.equal(find('fingerprint'), 'FingerprintPattern', 'an earlier name');
  const isIcon = new Map(Object.entries(lucideExports.icons).map(([name, component]) => [component, name]));
  for (const [name, component] of Object.entries(lucideExports)) {
    if (isIcon.has(component)) assert.equal(find(name), isIcon.get(component), name);
  }
  for (const name of ['icons', 'createLucideIcon', 'Icon', 'constructor', 'secure-shield', '', '-']) assert.equal(find(name), undefined, name);
});

test('both new helper files contain exactly one leading UTF-8 BOM', async () => {
  for (const filename of ['lucide-search.mjs', 'lucide-search.test.mjs']) {
    const bytes = await readFile(new URL(filename, import.meta.url));
    assert.equal(bytes.subarray(0, 3).toString('hex'), 'efbbbf', filename);
    assert.notEqual(bytes.subarray(3, 6).toString('hex'), 'efbbbf', filename);
  }
});