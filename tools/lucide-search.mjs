// What business and technical slides talk about, where the names, tags and categories of Lucide find nothing or something unfitting first
// ("quality" finds no icon, "cost" an incognito hat). One concept per line: its English words, its Japanese words, and the icons that fit,
// the best one first. A line without icons only translates: the search answers its English word well by itself.
const conceptLines = `
security secure | セキュリティ 安全 保護 | ShieldCheck Shield LockKeyhole
identity | 本人確認 アイデンティティ | IdCard FingerprintPattern UserCheck
cost expense | コスト 費用 経費 | Coins Wallet CircleDollarSign
speed fast | 速度 スピード 高速 迅速 | Zap Gauge Timer
growth | 成長 | TrendingUp ChartColumnIncreasing Sprout
risk | リスク | TriangleAlert ShieldAlert
approval approve | 承認 決裁 | BadgeCheck Stamp ClipboardCheck
schedule | スケジュール 予定 日程 |
team people staff employee | チーム メンバー 社員 人材 | UsersRound UserGroup
customer client | 顧客 お客様 | UserRound UserStar Store
partner | パートナー 提携 協業 | Handshake
data | データ |
integration | 連携 統合 | Blocks Plug Workflow
automation automate | 自動化 | RobotArm Workflow Bot
monitoring | 監視 モニタリング | Activity Radar Eye
incident | 障害 インシデント | Siren TriangleAlert
backup | バックアップ |
migration migrate | 移行 | ArrowRightLeft CloudUpload Truck
compliance legal | コンプライアンス 法令 法務 規制 | Scale ClipboardCheck Gavel
training education | 研修 教育 トレーニング | GraduationCap BookOpen Presentation
support | サポート 支援 問い合わせ | Headset LifeBuoy CircleQuestionMark
contract | 契約 | FilePenLine Signature Handshake
search | 検索 |
mail | メール |
meeting | 会議 打ち合わせ | Presentation MessagesSquare CalendarClock
mobile | モバイル スマートフォン スマホ | Smartphone TabletSmartphone
cloud | クラウド |
network | ネットワーク |
database | データベース |
ai | 人工知能 | BrainCircuit Sparkles Bot
performance | 性能 パフォーマンス | Gauge Zap TrendingUp
quality | 品質 | Award BadgeCheck Star
strategy | 戦略 | Compass ChessKnight Route
goal objective mission | 目標 目的 | Target Flag
innovation | イノベーション 革新 | Lightbulb Rocket Sparkles
decision | 意思決定 判断 | Signpost Split Gavel
process | プロセス 業務 手順 | Workflow ListOrdered Route
deployment launch | 展開 導入 デプロイ | Rocket CloudUpload PackageCheck
development | 開発 | CodeXml SquareTerminal
testing | テスト 検証 | FlaskConical ClipboardCheck TestTube
document | 文書 資料 書類 | FileText Files
knowledge | 知識 ナレッジ | Library BookOpen
communication | コミュニケーション 連絡 | MessagesSquare MessageCircle Megaphone
efficiency productivity | 効率 生産性 | Timer Zap TrendingUp
revenue sales profit | 売上 営業 収益 利益 | ChartColumnIncreasing Banknote ShoppingCart
budget | 予算 | Wallet Calculator PiggyBank
investment | 投資 | HandCoins TrendingUp PiggyBank
market | 市場 | Store ChartPie Globe
product | 製品 商品 | Package Box
project | プロジェクト 案件 | FolderKanban ClipboardList
plan planning | 計画 | ClipboardList CalendarRange Map
governance | ガバナンス 統制 | Landmark Gavel Scale
audit | 監査 | SearchCheck FileSearch ClipboardCheck
policy | ポリシー 方針 | ScrollText FileCheck
privacy | プライバシー 個人情報 | UserLock EyeOff LockKeyhole
access | アクセス | KeyRound DoorOpen LockKeyholeOpen
recovery | 復旧 回復 | RotateCcw ArchiveRestore LifeBuoy
infrastructure | インフラ 基盤 | Server Network Cloud
report | 報告 レポート | FileChartColumn ClipboardList FileText
global | グローバル 海外 | Globe Earth
threat attack | 脅威 攻撃 | ShieldAlert Bug Siren
analysis | 分析 | ChartColumn ChartLine
operations maintenance | 運用 保守 | Wrench Settings ToolCase
availability reliability uptime | 可用性 信頼性 稼働 | Activity ServerCog CircleCheck
scalability | 拡張性 | Scaling Layers
deadline | 期限 締め切り | CalendarClock AlarmClock Hourglass
payment billing | 支払 決済 請求 | CreditCard Banknote ReceiptText
marketing | マーケティング 広告 | Megaphone Target
hiring recruitment | 採用 | UserPlus UserSearch BriefcaseBusiness
problem challenge | 課題 問題 | CircleAlert TriangleAlert
solution | 解決 | Puzzle Lightbulb Wrench
comparison | 比較 | Columns2 Scale GitCompare
priority | 優先 | ListOrdered Flag Star
success achievement | 成功 達成 | Trophy CircleCheckBig
agent chatbot assistant | エージェント チャットボット | Bot BotMessageSquare
manufacturing | 製造 | Factory RobotArm
inventory | 在庫 | Boxes Warehouse
sustainability | サステナビリティ 脱炭素 | Leaf Recycle Sprout
authentication | 認証 | KeyRound FingerprintPattern ShieldLock
permission | 権限 |
encryption | 暗号 |
organization | 組織 |
user | ユーザー 利用者 |
accessibility | アクセシビリティ 障害者 |
improvement optimization | 改善 最適化 | TrendingUp SlidersHorizontal RefreshCw
transformation modernization | 変革 刷新 | RefreshCw Rocket ArrowRightLeft
responsibility role owner | 責任 役割 担当 | UserCheck UserStar
value benefit | 価値 効果 メリット | Gem Star TrendingUp
trust | 信頼 | Handshake ShieldCheck
time | 時間 | Clock Timer Hourglass
finance accounting | 財務 会計 経理 金融 | Landmark Calculator Coins
feature | 機能 | Blocks Puzzle SlidersHorizontal
idea | アイデア |
question | 質問 疑問 |
`;
// Each word of the table and what it stands for: the English word to look for and the icons of its concept.
export const lucideConcepts = new Map(conceptLines.trim().split('\n').flatMap((line) => {
  const [english, japanese, icons] = line.split('|').map((column) => column.split(' ').filter(Boolean));
  return [...english.map((word) => [word, { word, icons }]), ...japanese.map((word) => [word, { word: english[0], icons }])];
}));
const japanese = /[\p{scx=Han}\p{scx=Hira}\p{scx=Kana}]/u;
// Japanese writes words together ("クラウド移行"), so a text in it is read as the listed words in it, the longest first, and its Latin ones.
const listedInJapanese = new RegExp([...lucideConcepts.keys()].filter((word) => japanese.test(word))
  .sort((left, right) => right.length - left.length).concat('[a-z0-9]+').join('|'), 'g');

function words(value) {
  return value
    .replace(/([A-Z])([A-Z][a-z])/g, '$1 $2')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .toLowerCase()
    .match(/[\p{L}\p{N}]+/gu) ?? [];
}

function queryTerms(query) {
  return words((query ?? '').normalize('NFKC'))
    .flatMap((word) => japanese.test(word) ? word.match(listedInJapanese) ?? [word] : [word])
    .map((word) => {
      const concept = lucideConcepts.get(word) ?? lucideConcepts.get(word.replace(/ies$/, 'y')) ?? lucideConcepts.get(word.replace(/s$/, ''));
      return { word: concept && japanese.test(word) ? concept.word : word, icons: concept?.icons ?? [], concept };
    });
}

// The words of an icon do not change, and the names near to one unknown name take a dozen searches.
const knownWords = new WeakMap();
function wordsOf([name, metadata]) {
  let known = knownWords.get(metadata);
  if (known?.name !== name) {
    const nameWords = words(name);
    known = { name, nameWords, allWords: [...nameWords, ...metadata.tags.flatMap(words), ...metadata.categories.flatMap(words)] };
    knownWords.set(metadata, known);
  }
  return known;
}

// The icons that every term fits, the best first: the icon of that name, those of the concept, then by the words of the name, by the start
// of the name, by tags and categories, and by the start of a word; among equals the plain icon ("Cog") before its variants ("CalendarCog").
function rankedIcons(entries, terms) {
  const query = terms.map(({ word }) => word);
  const normalizedQuery = query.join(' ');
  const compactQuery = query.join('');
  const ranked = [];
  for (const entry of entries) {
    let rank = 0;
    let place = 0;
    let parts = 0;
    if (terms.length) {
      const { name, nameWords, allWords } = wordsOf(entry);
      const normalizedName = nameWords.join(' ');
      const listed = terms.map(({ icons }) => icons.includes(name));
      place = Math.max(...terms.map(({ icons }, index) => listed[index] ? icons.indexOf(name) : icons.length));
      parts = nameWords.length;
      if (normalizedName === normalizedQuery || nameWords.join('') === compactQuery) {
        rank = 0;
      } else if (listed.every(Boolean)) {
        rank = 1;
      } else if (query.every((term) => nameWords.includes(term))) {
        rank = 2;
      } else if (normalizedName.startsWith(normalizedQuery)) {
        rank = 3;
      } else if (query.every((term, index) => listed[index] || allWords.includes(term))) {
        rank = 4;
      } else if (query.every((term, index) => listed[index] || allWords.some((word) => word.startsWith(term)))) {
        rank = 5;
      } else {
        continue;
      }
    }
    ranked.push({ entry, rank, place, parts });
  }
  ranked.sort((left, right) => left.rank - right.rank || left.place - right.place || left.parts - right.parts
    || (left.entry[0] < right.entry[0] ? -1 : left.entry[0] > right.entry[0] ? 1 : 0));
  return ranked.map(({ entry }) => entry);
}

// The first of each list, then the second of each, and so on, none twice.
function inTurn(lists) {
  const rounds = Array.from({ length: Math.max(0, ...lists.map((list) => list.length)) }, (_, index) => lists.flatMap((list) => list.slice(index, index + 1)));
  return [...new Set(rounds.flat())];
}

// Every word of the query has to fit. When no icon fits them all ("customer support", "顧客サポート"), the listed concepts among them answer.
export function searchLucideIcons(entries, query) {
  const terms = queryTerms(query);
  const found = rankedIcons(entries, terms);
  return found.length ? found : inTurn(terms.flatMap(({ concept }) => concept ? [rankedIcons(entries, [concept])] : []));
}

// Names of the library near to one it does not have: the icons that fit all of its words, then all but one ("shield-check-solid"), then a
// single one. A word that finds nothing ("databse") is cut from its end until it does; one or two letters count only as a word of the library
// ("up", not the "fa" of another one).
export function nearLucideNames(entries, name, limit = 5) {
  const search = (parts) => rankedIcons(entries, queryTerms(parts.join(' ')));
  const parts = words(name).flatMap((word) => {
    if (word.length < 3) return entries.some((entry) => wordsOf(entry).allWords.includes(word)) ? [word] : [];
    for (let length = word.length; length > 2; length -= 1) {
      if (search([word.slice(0, length)]).length) return [word.slice(0, length)];
    }
    return [];
  });
  if (!parts.length) return [];
  const without = parts.map((_, index) => parts.toSpliced(index, 1)).filter((others) => others.length).reverse();
  const near = [...search(parts), ...inTurn(without.map(search)), ...inTurn(parts.map((part) => search([part])))];
  return [...new Set(near.map(([icon]) => icon))].slice(0, limit);
}

// Finds the icon that a name means in any spelling (shield-check, shield_check, ShieldCheck), under its present name or an earlier one that
// the library still exports. Returns the present name.
export function lucideNameFinder(moduleExports, canonicalIcons = moduleExports.icons) {
  const spelling = (name) => words(name).join('');
  const canonical = new Map(Object.entries(canonicalIcons).map(([name, component]) => [component, name]));
  const known = new Map();
  for (const [name, component] of [...Object.entries(canonicalIcons), ...Object.entries(moduleExports)]) {
    if (canonical.has(component) && !known.has(spelling(name))) known.set(spelling(name), canonical.get(component));
  }
  return (name) => known.get(spelling(name));
}

export function resolveLucideIcon(moduleExports, name, canonicalIcons = moduleExports.icons) {
  if (!canonicalIcons) return undefined;
  if (Object.hasOwn(canonicalIcons, name)) return { name, component: canonicalIcons[name] };
  if (!Object.hasOwn(moduleExports, name)) return undefined;
  const component = moduleExports[name];
  if (component === null || (typeof component !== 'object' && typeof component !== 'function')) return undefined;
  const canonical = Object.entries(canonicalIcons).find(([, candidate]) => candidate === component);
  return canonical ? { name: canonical[0], component } : undefined;
}