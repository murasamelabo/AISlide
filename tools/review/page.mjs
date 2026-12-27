// The review page of AISlide review mode (experimental), served by tools/review-server.mjs on 127.0.0.1. It reads the deck and its
// comments with the token of the review URL and changes only comments. Text from the deck and from comments is always set as text.
import { pointNow } from './places.mjs';

const japanese = (navigator.language ?? '').toLowerCase().startsWith('ja');
const TEXT = japanese ? {
	app: 'AISlide レビュー', experimental: '試験運用', slides: 'スライド一覧', previous: '← 前へ', next: '次へ →', commentSlide: 'スライド全体にコメント',
	commentDeck: 'デッキ全体にコメント',
	position: (n, total) => `${n} / ${total}`, revision: value => `リビジョン ${value}`,
	aiWaiting: 'AI が送信を待っています', aiIdle: 'AI は待機していません', reviewFinished: 'レビュー完了',
	send: count => (count ? `AI に送る（未対応 ${count} 件）` : 'AI に送る'),
	finish: 'レビューを完了', finishHelp: 'これ以上の変更はないと AI に伝えます。未対応のコメントは、AI に送るか、解決済みにするか、削除してから使えます。表示中のスライドの画像が出るまでは使えません。',
	hint: 'スライドをクリックすると、その場所の要素にコメントを付けられます。← → キーでスライドを移動できます。',
	newComment: n => `新しいコメント（スライド ${n}）`, newDeckComment: '新しいコメント（デッキ全体）', target: '対象', request: '直してほしいこと',
	placeholder: '例: この見出しをもう少し短くしてください', placeholderDeck: '例: 最後に参考資料のスライドを追加してください',
	add: 'コメントを追加', cancel: 'キャンセル', thisSlide: 'このスライド', allSlides: 'すべてのスライド',
	scopeLabel: 'コメントを表示するスライド', statusLabel: '表示するコメントの状態',
	filters: { active: '解決済み以外', all: 'すべての状態', open: '未対応', addressed: 'AI が対応済み', needs_user: 'AI からの確認', resolved: '解決済み' },
	statuses: { open: '未対応', addressed: 'AI が対応済み', needs_user: 'AI からの確認', resolved: '解決済み' },
	targetPoint: 'この位置（要素を指定しない）', targetSlide: 'スライド全体', targetDeck: 'デッキ全体', deckHeading: 'デッキ全体へのコメント',
	types: { text: 'テキスト', rect: '四角形', polygon: '多角形', shape: '図形', table: '表', chart: 'グラフ', picture: '画像', connector: '線', group: 'グループ' },
	layers: { master: 'マスター', layout: 'レイアウト' },
	you: 'あなた', assistant: 'AI', sent: '送信済み', seen: 'AI が確認済み', notSent: '未送信', resolvedUnsent: '送らずに解決済み', atRevision: value => `リビジョン ${value} で対応`,
	edit: '編集', save: '保存', resolve: '解決済みにする', reopen: '再依頼する', reply: '返信して再依頼', reopenResolved: '開き直す', remove: '削除',
	replyPlaceholder: '追加で伝えたいこと（省略できます）', confirmRemove: 'このコメントを削除しますか？',
	confirmResolveUnsent: 'この依頼は、まだ AI に送っていません。送らずに解決済みにしますか？',
	confirmResolveUnread: 'この依頼は、AI がまだ読んでいません。解決済みにすると、AI には届きません。解決済みにしますか？',
	confirmDiscard: '入力した文や、選んだ図解・画像は、まだ保存されていません。破棄しますか？',
	draftSlideGone: 'このコメントのスライドは削除されました。付け先のスライドをクリックしてください。',
	unsent: '保存されていない内容です。図解は ID で、画像は名前で示しています。コピーして、新しいレビュー URL のページで使えます。', partsList: ids => `図解: ${ids.join(', ')}`,
	none: 'このスライドにはまだコメントがありません。スライドをクリックして追加できます。', noneSlide: 'このスライドには、条件に合うコメントはありません。',
	noneAll: '条件に合うコメントはありません。',
	removedSlide: '削除されたスライド', slideHeading: (n, title) => `スライド ${n}: ${title}`, slideImage: n => `スライド ${n} のプレビュー`,
	sentWaiting: 'AI に送りました。AI が作業を始めます。',
	sentIdle: 'AI に送りました。AI は今は待機していないので、チャットで「レビューのコメントを反映して」と伝えてください。',
	finishedWaiting: 'レビューの完了を AI に伝えました。',
	finishedIdle: 'レビューを完了にしました。AI は今は待機していないので、チャットで「レビューは完了」と伝えてください。',
	finishOpen: '未対応のコメントがあるため、レビューを完了できませんでした。直してほしいコメントは「AI に送る」で送ってください。送らないコメントは、解決済みにするか削除してから、もう一度押してください。',
	finishChanged: 'デッキが更新されていたため、レビューを完了できませんでした。新しいリビジョンのスライドを確かめてから、もう一度押してください。',
	confirmFinishQuestions: n => `AI からの確認が ${n} 件残っています。このままレビューを完了しますか？`,
	confirmFinishTyping: '入力した文や、選んだ図解・画像は、まだ保存されていません。このままレビューを完了しますか？',
	keptTyping: '保存しました。そのあとに入力した文や、選んだ図解・画像は、コメントの編集欄に残っています。もう一度保存すると反映されます。',
	commentChanged: 'このコメントは、編集欄を開いた後に別の保存で変わっていたため、保存しませんでした。今の内容を確かめてから、もう一度保存してください。入力した文や選んだ図解は残っています。',
	commentAnswered: 'このコメントは、編集欄を開いた後に AI が回答したか、解決済みになったため、保存しませんでした。入力した文や選んだ図解は残っています。今の内容を確かめてから、返信として送ってください。',
	commentReopened: 'このコメントは、返信欄を開いた後に別の画面で再依頼されたため、送りませんでした。入力した文や選んだ図解は編集欄に残っています。保存すると、今の依頼がこの内容に置き換わります。',
	commentChangedNothing: 'このコメントは別の操作で先に変わっていたため、何もしませんでした。今の内容を確かめてください。',
	commentGone: 'このコメントは、別の画面で削除されていました。',
	commentGoneMoved: 'このコメントは、別の画面で削除されていました。入力した文や、選んだ図解・添えた画像は、新しいコメントの欄に移しました。付け先を確かめてから追加してください。',
	commentGoneMovedOverflow: max => `このコメントは、別の画面で削除されていました。入力した文や、選んだ図解・添えた画像は、新しいコメントの欄に移しました。図解は ${max} 個までしか添えられないため、添えきれなかった図解の ID は本文の最後に書き足しました。付け先を確かめてから追加してください。`,
	deleting: '削除しています…',
	slideChanged: 'コメントの付け先を選んだ後に、このスライドが変わりました。今のスライドで付け先を確かめてから、もう一度追加してください。入力した文は残っています。',
	added: 'コメントを追加しました。', updated: 'デッキが更新されました。', loading: '読み込み中…', renderFailed: 'このスライドを表示できませんでした。',
	retry: 'もう一度読み込む', imageTimeout: '時間内に画像が届きませんでした。',
	closed: 'このデッキはもう開かれていません。AI に新しいレビュー URL を頼んでください。',
	offline: 'AISlide の MCP サーバーに接続できません。サーバーが止まった可能性があります。',
	noToken: 'この URL には合言葉（#token=…）が含まれていません。AI から受け取った URL をそのまま開き直してください。',
	badToken: '合言葉が違います。AI から受け取った最新の URL を開き直してください。',
	savedTo: path => `コメントの保存先: ${path}`, memoryOnly: 'コメントはサーバーのメモリーにだけあります（--output-dir の指定なし）。サーバーを止めると消えます。',
	saveError: message => `コメントのファイルを保存できませんでした: ${message}`,
	elementGone: '（この要素は今はありません）', slideGone: title => `（スライド${title ? `「${title}」` : ''}は今はありません）`, failed: message => `操作できませんでした: ${message}`,
	pickParts: '図解を選ぶ', askParts: 'AI に図解の候補を聞く', askPartsText: 'ここに合う図解パーツの候補を 2〜3 個、理由を添えて提案してください。',
	galleryTitle: '図解パーツを選ぶ', gallerySearch: '図解パーツを検索（例: フロー、比較、pyramid）',
	galleryNote: '見本は、合成した例を描いた画像です。図解の形を示すもので、事実のデータではありません。',
	sample: '見本', sampleFailed: '見本を表示できません', picked: (n, max) => `選んだ図解 ${n} / ${max}`, attach: '添える',
	partsMax: max => `図解は ${max} 個まで添えられます。`, removePart: name => `${name} を外す`,
	partsNeedText: '図解を添えて返信するときは、どう使ってほしいかを書いてください。', partsNotAttached: '選んだ図解を添える欄がもうないため、添えませんでした。',
	partsOverflow: max => `図解は ${max} 個までしか添えられないため、添えきれなかった図解の ID を本文の最後に書き足しました。`,
	suggestionsReopened: 'このコメントは別の画面で再依頼されていたため、返信欄を開きませんでした。AI が提案した図解は、編集欄の「図解を選ぶ」から選べます。',
	partsUnavailable: 'このサーバーでは図解パーツを選べません。', partsLoadFailed: message => `図解パーツの一覧を読み込めませんでした: ${message}`,
	families: { Charts: 'グラフ', Diagrams: '図解' }, searchResults: n => `検索結果（${n} 件）`, noParts: '条件に合う図解パーツはありません。',
	attached: '添えた図解', suggested: 'AI が提案した図解', useSuggested: '選んだ図解で返信する', useSuggestedText: 'この図解でお願いします。',
	pickSuggestion: name => `${name} を選ぶ`,
	pickImages: '画像を添付', attachHint: max => `貼り付け、ドロップ、本文に書いたファイルのパスでも添付できます（${max} 枚まで）。`,
	attachedImages: '添えた画像', removeImage: name => `${name} を外す`, imageLoading: name => `${name} を読み込み中…`,
	imagesMax: max => `画像は ${max} 枚まで添えられます。`,
	imagesWaiting: 'ほかのタブも含め、開いている欄で保存を待つ画像が上限に達しています。画像を添えたコメントを追加するか取り消してから、もう一度添えてください。画像を添えたまま閉じたタブがあれば、その画像は数分後に外れます。',
	imageFailed: (name, message) => `${name} を添付できませんでした: ${message}`,
	pathFailed: (path, message) => `${path} の画像を添付できませんでした: ${message}`,
	imagesMissed: (reasons, adding) => `${reasons.map(reason => reason.replace(/[。.]$/, '')).join('。')}。${adding ? 'コメントはまだ追加していません。添付できなかった画像を除いて追加するときは、もう一度「コメントを追加」を押してください。' : '変更はまだ保存していません。添付できなかった画像を除いて保存するときは、もう一度「保存」を押してください。'}`,
	imageUnsupported: 'この画像は読み込めません。PNG、JPEG、WebP、GIF、SVG の画像を添付してください。',
	imageTooLarge: '画像を小さくしても、送れる大きさに収まりませんでした。', svgTooLarge: kib => `SVG 画像は ${kib} KiB までです。`,
	imagesGone: n => `${n} 枚の画像がサーバーに残っていなかったため、外しました。もう一度添付してください。`,
	imagesClosed: '画像は、AI が回答する前の最初の依頼にだけ添えられます。この欄で添えた画像は外しました。必要なら新しいコメントに添えてください。',
	imagesDropped: (names, max) => `画像は ${max} 枚までしか添えられないため、${names.join('、')} は外しました。必要なら、ほかの画像を外してから添付し直してください。`,
	imagesNotAttached: '画像を添える欄がもうないため、添えませんでした。', imagesList: names => `画像: ${names.join(', ')}（画像そのものは残りません）`,
	imageView: name => `${name} を大きく表示`, closeViewer: '閉じる',
} : {
	app: 'AISlide review', experimental: 'Experimental', slides: 'Slides', previous: '← Previous', next: 'Next →', commentSlide: 'Comment on the whole slide',
	commentDeck: 'Comment on the whole deck',
	position: (n, total) => `${n} / ${total}`, revision: value => `Revision ${value}`,
	aiWaiting: 'The assistant is waiting for you', aiIdle: 'The assistant is not waiting', reviewFinished: 'Review finished',
	send: count => (count ? `Send to AI (${count} open)` : 'Send to AI'),
	finish: 'Finish review', finishHelp: 'Tell the assistant that you want no more changes. With open comments, send them to the AI, resolve or delete them first. It waits until the image of the slide shown has loaded.',
	hint: 'Click the slide to comment on the element at that spot. Use the ← → keys to move between slides.',
	newComment: n => `New comment (slide ${n})`, newDeckComment: 'New comment (whole deck)', target: 'Target', request: 'What to change',
	placeholder: 'For example: make this heading shorter', placeholderDeck: 'For example: add a references slide at the end',
	add: 'Add comment', cancel: 'Cancel', thisSlide: 'This slide', allSlides: 'All slides',
	scopeLabel: 'Slides to show comments for', statusLabel: 'Status of comments to show',
	filters: { active: 'Not resolved', all: 'All', open: 'Open', addressed: 'Addressed by AI', needs_user: 'Question from AI', resolved: 'Resolved' },
	statuses: { open: 'Open', addressed: 'Addressed by AI', needs_user: 'Question from AI', resolved: 'Resolved' },
	targetPoint: 'This spot (no element)', targetSlide: 'The whole slide', targetDeck: 'The whole deck', deckHeading: 'Comments on the whole deck',
	types: { text: 'Text', rect: 'Rectangle', polygon: 'Polygon', shape: 'Shape', table: 'Table', chart: 'Chart', picture: 'Picture', connector: 'Line', group: 'Group' },
	layers: { master: 'master', layout: 'layout' },
	you: 'You', assistant: 'AI', sent: 'Sent', seen: 'Seen by AI', notSent: 'Not sent', resolvedUnsent: 'Resolved without sending', atRevision: value => `addressed in revision ${value}`,
	edit: 'Edit', save: 'Save', resolve: 'Resolve', reopen: 'Ask again', reply: 'Reply and ask again', reopenResolved: 'Reopen', remove: 'Delete',
	replyPlaceholder: 'Anything to add (optional)', confirmRemove: 'Delete this comment?',
	confirmResolveUnsent: 'This request has not been sent to the AI. Resolve it without sending?',
	confirmResolveUnread: 'The AI has not read this request yet. Once resolved, it does not reach the AI. Resolve it?',
	confirmDiscard: 'What you typed or chose is not saved. Discard it?',
	draftSlideGone: 'The slide of this comment was removed. Click a slide to choose where the comment goes.',
	unsent: 'What was not saved, with parts named by their IDs and images by their names. Copy it to use on the page of a new review URL.', partsList: ids => `Parts: ${ids.join(', ')}`,
	none: 'No comments on this slide yet. Click the slide to add one.', noneSlide: 'No comments on this slide match.',
	noneAll: 'No comments match.',
	removedSlide: 'Removed slides', slideHeading: (n, title) => `Slide ${n}: ${title}`, slideImage: n => `Preview of slide ${n}`,
	sentWaiting: 'Sent. The assistant starts working on it.',
	sentIdle: 'Sent. The assistant is not waiting now: tell it in the chat to apply the review comments.',
	finishedWaiting: 'The assistant knows that the review is finished.',
	finishedIdle: 'Review finished. The assistant is not waiting now: tell it in the chat that the review is finished.',
	finishOpen: 'Not finished: some comments are open. Send the ones that you want done with Send to AI; resolve or delete the others, then press it again.',
	finishChanged: 'Not finished: the deck has been updated. Look at the slides of the new revision, then press it again.',
	confirmFinishQuestions: n => `${n} question(s) from the AI have no answer. Finish the review anyway?`,
	confirmFinishTyping: 'What you typed or chose is not saved. Finish the review anyway?',
	keptTyping: 'Saved. What you typed or chose since is in the edit box of the comment; save again to apply it.',
	commentChanged: 'Not saved: another save changed this comment after its edit box was opened. Check the comment as it is now, then save again. What you typed or chose is still here.',
	commentAnswered: 'Not saved: after the edit box was opened, the AI answered this comment or it was resolved. What you typed or chose is still here. Check the comment as it is now, then send it as a reply.',
	commentReopened: 'Not sent: after the reply box was opened, this comment was opened again elsewhere. What you typed or chose is in its edit box now; saving it replaces the current request.',
	commentChangedNothing: 'Nothing was done: this comment had changed first. Check it as it is now.',
	commentGone: 'This comment was deleted elsewhere.',
	commentGoneMoved: 'This comment was deleted elsewhere. What you typed, chose or attached is in the new comment box now; check where it goes, then add it.',
	commentGoneMovedOverflow: max => `This comment was deleted elsewhere. What you typed, chose or attached is in the new comment box now; only ${max} parts can be attached, so the IDs of those that did not fit are at the end of the text. Check where it goes, then add it.`,
	deleting: 'Deleting…',
	slideChanged: 'This slide changed after you chose where the comment goes. Check the target on the slide as it is now, then add the comment again. Your text is still here.',
	added: 'Comment added.', updated: 'The deck has been updated.', loading: 'Loading…', renderFailed: 'This slide could not be shown.',
	retry: 'Try again', imageTimeout: 'The image did not arrive in time.',
	closed: 'This deck is no longer open. Ask the assistant for a new review URL.',
	offline: 'Cannot reach the AISlide MCP server. It may have stopped.',
	noToken: 'This URL has no token (#token=…). Open the URL the assistant gave you, unchanged.',
	badToken: 'The token is wrong. Open the latest URL the assistant gave you.',
	savedTo: path => `Comments are saved to ${path}`, memoryOnly: 'Comments are kept in the server\'s memory only (no --output-dir) and end with it.',
	saveError: message => `The comment file could not be saved: ${message}`,
	elementGone: '(this element is gone)', slideGone: title => `(the slide${title ? ` "${title}"` : ''} is gone)`, failed: message => `That did not work: ${message}`,
	pickParts: 'Choose parts', askParts: 'Ask the AI for parts', askPartsText: 'Suggest 2-3 part presets that would fit here, each with the reason.',
	galleryTitle: 'Choose part presets', gallerySearch: 'Search part presets (for example: flow, comparison, pyramid)',
	galleryNote: 'The samples draw synthetic examples. They show the form of each part, not factual data.',
	sample: 'Sample', sampleFailed: 'The sample could not be shown', picked: (n, max) => `Chosen ${n} / ${max}`, attach: 'Attach',
	partsMax: max => `You can attach up to ${max} parts.`, removePart: name => `Remove ${name}`,
	partsNeedText: 'A reply with parts says what to do with them: add a few words.', partsNotAttached: 'The chosen parts were not attached: their form is gone.',
	partsOverflow: max => `Only ${max} parts can be attached: the IDs of those that did not fit are at the end of the text.`,
	suggestionsReopened: 'No reply box was opened: this comment was opened again elsewhere. The parts that the AI suggested can be chosen with Choose parts in its edit box.',
	partsUnavailable: 'This server offers no part presets.', partsLoadFailed: message => `The part presets could not be loaded: ${message}`,
	families: { Charts: 'Charts', Diagrams: 'Diagrams' }, searchResults: n => `Search results (${n})`, noParts: 'No part presets match.',
	attached: 'Attached parts', suggested: 'Parts the AI suggests', useSuggested: 'Reply with the chosen parts', useSuggestedText: 'Please use these parts.',
	pickSuggestion: name => `Choose ${name}`,
	pickImages: 'Attach images', attachHint: max => `You can also paste or drop images, or write the path of an image file in the text (up to ${max}).`,
	attachedImages: 'Attached images', removeImage: name => `Remove ${name}`, imageLoading: name => `Loading ${name}…`,
	imagesMax: max => `You can attach up to ${max} images.`,
	imagesWaiting: 'Images that wait in open forms, in other tabs too, have reached the limit. Add or cancel a comment that holds images, then attach this one again. The images of a tab closed with images attached give way after a few minutes.',
	imageFailed: (name, message) => `${name} could not be attached: ${message}`,
	pathFailed: (path, message) => `The image at ${path} could not be attached: ${message}`,
	imagesMissed: (reasons, adding) => `${reasons.map(reason => reason.replace(/[。.]$/, '')).join('. ')}. ${adding ? 'The comment is not added yet. To add it without the images that could not be attached, press Add comment again.' : 'The change is not saved yet. To save it without the images that could not be attached, press Save again.'}`,
	imageUnsupported: 'This image cannot be read. Attach a PNG, JPEG, WebP, GIF or SVG image.',
	imageTooLarge: 'The image does not fit the size that can be sent, even scaled down.', svgTooLarge: kib => `An SVG image can be at most ${kib} KiB.`,
	imagesGone: n => `${n} image(s) were no longer kept by the server and were removed. Attach them again.`,
	imagesClosed: 'Images go with the first request of a comment only, before the AI answers it. The images attached here were removed; attach them to a new comment if you need them.',
	imagesDropped: (names, max) => `Only ${max} images can be attached, so ${names.join(', ')} ${names.length === 1 ? 'was' : 'were'} removed; to keep ${names.length === 1 ? 'it' : 'them'}, remove another image and attach ${names.length === 1 ? 'it' : 'them'} again.`,
	imagesNotAttached: 'The images were not attached: their form is gone.', imagesList: names => `Images: ${names.join(', ')} (the images themselves are not kept)`,
	imageView: name => `Show ${name} larger`, closeViewer: 'Close',
};
// The categories of part_catalog in Japanese. The names and the sample texts of the presets stay in English; the English page uses the
// category names of the catalog.
const CATEGORY_JA = {
	'pie-chart': '円・ドーナツグラフ', 'vertical-bar-graph': '縦棒グラフ', 'add-vertical-bar-graph': '積み上げ縦棒グラフ', '100-add-vertical-bar-graph': '100% 積み上げ縦棒グラフ',
	'horizontal-bar-graph': '横棒グラフ', 'area-graph': '面グラフ', 'water-fall': 'ウォーターフォール', 'line-graph': '折れ線グラフ', infographic: 'ピクトグラム', scatter: '散布図',
	tree: 'ツリー', pyramid: 'ピラミッド', flow: '横のフロー', 'vertical-flow': '縦のフロー', cycle: 'サイクル', 'before-after': 'ビフォー・アフター', map: '地図',
	puzzle: 'パズル・ハニカム', radiation: '放射', correlation: '関係図', matrix: 'マトリクス', venn: 'ベン図', cross: '式', set: '少数のグループ', 'list-set': '多数のグループ',
	contrast: '項目の比較', 'scale-contrast': '規模の比較', grow: 'TAM / SAM / SOM', layer: 'レイヤー', triangle: '三角形', step: 'ステップ', 'gantt-chart': 'ガントチャート',
	list: '縦のリスト', 'list-horizontal': '横のリスト', 'list-enumeration': '列挙', ranking: 'ランキング', interactive: 'インタラクティブ（試作）',
};

const $ = id => document.getElementById(id);
const deckId = decodeURIComponent(location.pathname.split('/').at(-1) ?? '');
const tokenKey = `aislide-review-token:${deckId}`;
const token = (() => {
	const match = /(?:^#|&)token=([A-Za-z0-9_-]+)/.exec(location.hash);
	if (match) {
		sessionStorage.setItem(tokenKey, match[1]);
		// The token stays in this tab only, not in the address bar where a screenshot or a copied link would carry it.
		history.replaceState(null, '', location.pathname + location.search);
		return match[1];
	}
	return sessionStorage.getItem(tokenKey);
})();

let deckState = null;
let layout = null;
let comments = [];
let commentsVersion = -1;
// The making of the slides that the comments name (layout.making): the names of slides and elements change with each rebuild of the deck
// from its report, so the page shows slides and comments of the same making only.
let commentsMaking = null;
// The comments that the page holds as changed by a save of its own since the last read of the list, each with the version of the list
// after that change.
const heldChanges = new Map();
// The comments whose deletion the page has sent. Their cards offer nothing more, so that no form opens on a comment that is going away and
// takes text that the deletion would throw away. A deletion that fails gives the card its buttons back.
const deleting = new Set();
let current = 0;
let currentSlideId = null;
let scope = 'slide';
let statusFilter = 'active';
let draft = null;
let editing = null;
// Whether the cards are behind what the page has read, because the user was in a form then (typingInForm).
let cardsWait = false;
// Whether Finish review is on its way to the server: the button takes no second click meanwhile.
let finishing = false;
let failures = 0;
let thumbnailRun = 0;
let refreshRun = 0;
let imageRun = 0;
// The key (hash|index) of the image on the stage once it has loaded. Until the image of the current slide is there, the stage takes no
// clicks: the frames that a click picks from belong to the current slide.
let shownImage = null;
// What the stage shows: loading, shown, failed (with Try again) or stale: the server had no image for the revision of the page because the
// deck changed meanwhile, and the next poll loads the image of the revision that it finds, which may be the same one again.
let stageState = 'loading';
// The thumbnails of the slide list come one after another. One that did not come because the deck changed meanwhile or the core was busy
// is asked for again at a later poll; after any other failure it stays empty, and the slide reports the failure when it is shown.
let thumbnailsLoading = false;
let thumbnailsMissed = false;
// The full-size images of the slides, as object URLs, are kept while they fit in IMAGE_BYTES: the least recently used go first, never the
// image of the current slide. The slide list shows small copies, THUMBNAIL_WIDTH pixels wide, so a long deck does not keep every full-size
// image. A new revision drops the images and the copies of the earlier one.
const IMAGE_BYTES = 16 * 1048576;
const THUMBNAIL_WIDTH = 336;
// An image that has not arrived by then counts as failed, and the stage offers to load it again. The server answers sooner: by default it
// waits 30 seconds for a busy core.
const IMAGE_TIMEOUT_MS = 120000;
// The pointer finds a thin element, such as a line, within this many screen pixels of it (see elementsAt).
const HIT_SLOP = 4;
const images = new Map();
const thumbnails = new Map();
// The part presets that the server offers for requests (GET /parts), read once: null until then, false when the server offers none. A read
// that fails is tried again after PARTS_RETRY_MS, or when the user opens the gallery.
let partList = null;
let partListLoading = null;
let partsAskedAt = 0;
const PARTS_RETRY_MS = 30000;
// The sample pictures of the presets, as object URLs. They are few and small, and never change, so they stay for the life of the page.
const partSamples = new Map();
// The gallery while it is open: the form that opened it (owner, the new comment or the form of a comment), the presets that the form held
// then (base), the presets chosen in it and the search. Attach changes the presets of the owner as the user changed them in the gallery
// (attachParts). The owner stays while the gallery is open: a save that comes back meanwhile, or a read that finds its comment deleted, does
// not close it, and a form that takes its place, such as the edit of a comment just added or a new comment given another place, takes the
// gallery too (handGallery). The category shown last stays for the next time it opens.
let gallery = null;
// The gallery while the catalog that it shows is read, from the click on Choose parts: the form that it is to open on (owner). The form
// stays, and is handed on, as it does while the gallery is open, so that the gallery opens on the form that holds it once the catalog
// is read. A later click takes its place.
let galleryLoading = null;
let galleryCategory = null;
// The presets that the user ticked among the suggestions of the AI, by comment: they go with the reply.
const picks = new Map();
// Images. The first request of a comment carries up to attachment_limits.max images, which the user pastes, drops, chooses with the file
// picker, or names by the path of a file written in the text. Each is converted and uploaded as soon as it is attached (attachImages): a
// form holds the images uploaded for it (form.attachments, of which originalAttachments are those that it started with), and the save of
// the form gives them to its comment. uploads holds the images on their way, each with the form that it was attached to (owner). A form
// that takes the place of another, such as the composer given another place, takes the images on their way to it too: handGallery records
// the change in forwarded, and holderOf follows it.
const uploads = new Set();
let imagesAttached = 0;
const forwarded = new WeakMap();
// The pictures of images, as promises of object URLs by attachment ID: those uploaded from this page, and those of requests loaded since.
// Each keeps its image in memory until no comment, form or the viewer holds the image any more (pruneAttachmentUrls).
const attachmentUrls = new Map();
let pruneTimer = 0;
// The form that the file picker is open on, from the click that opens it until it gives its files or is dismissed (pickerHeldBy), and the
// timers that read paths written in a form once the typing pauses.
let pickerOwner = null;
const pathTimers = new WeakMap();
// The samples of the gallery load once their card comes into view.
const sampleObserver = new IntersectionObserver(entries => {
	for (const entry of entries) {
		if (!entry.isIntersecting) continue;
		sampleObserver.unobserve(entry.target);
		showSample(entry.target);
	}
}, { rootMargin: '160px' });

function element(tag, options = {}, children = []) {
	const node = document.createElement(tag);
	if (options.className) node.className = options.className;
	if (options.text !== undefined) node.textContent = options.text;
	for (const [name, value] of Object.entries(options.attributes ?? {})) node.setAttribute(name, value);
	for (const child of children) if (child) node.append(child);
	return node;
}

let noticeTimer;
function notice(message) {
	const box = $('notice');
	box.textContent = message;
	box.hidden = false;
	clearTimeout(noticeTimer);
	noticeTimer = setTimeout(() => { box.hidden = true; }, 6000);
}
function fatal(message) {
	const box = $('fatal');
	box.replaceChildren(element('p', { text: message }));
	// The page goes with the deck, but text that the user typed and did not save stays here to copy, with the IDs of the presets chosen.
	const texts = unsentTexts();
	if (texts.length) {
		box.append(element('p', { text: TEXT.unsent }), element('textarea', { text: texts.join('\n\n'), attributes: { readonly: '', rows: '6', 'aria-label': TEXT.unsent } }));
	}
	box.hidden = false;
	$('main').hidden = true;
	$('send').disabled = true;
	$('finish').disabled = true;
	// The gallery goes with the page: an open one closes, and one that waits for the catalog does not open. So does a picture shown large.
	galleryLoading = null;
	closeGallery();
	if ($('viewer').open) $('viewer').close();
}

async function call(path, { method = 'GET', body, timeout } = {}) {
	const response = await fetch(`/api/decks/${encodeURIComponent(deckId)}${path}`, {
		method, cache: 'no-store', credentials: 'omit', signal: timeout ? AbortSignal.timeout(timeout) : undefined,
		headers: { 'X-AISlide-Review-Token': token ?? '', ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) },
		body: body === undefined ? undefined : JSON.stringify(body),
	});
	if (!response.ok) {
		const reply = await response.json().catch(() => ({}));
		const error = new Error(reply.error ?? response.statusText);
		error.status = response.status;
		// A word that the page acts on, such as slide_changed, and the images that a save named and the server no longer keeps.
		error.code = reply.code;
		error.missing = reply.missing;
		throw error;
	}
	return response;
}
const json = async (path, options) => (await call(path, options)).json();

// The full-size image of a slide of the current revision, as { blob, url }. Each use makes it the most recently used.
function imageFor(index) {
	const key = `${layout.hash}|${index}`;
	const known = images.get(key);
	if (known) {
		images.delete(key);
		images.set(key, known);
		return known.loading;
	}
	const entry = { bytes: 0 };
	entry.loading = call(`/pages/${index}?hash=${encodeURIComponent(layout.hash)}`, { timeout: IMAGE_TIMEOUT_MS })
		.then(response => response.blob())
		.then(blob => {
			entry.bytes = blob.size;
			trimImages(key);
			return { blob, url: URL.createObjectURL(blob) };
		});
	images.set(key, entry);
	entry.loading.catch(() => { if (images.get(key) === entry) images.delete(key); });
	return entry.loading;
}
function dropImage(key) {
	const entry = images.get(key);
	images.delete(key);
	entry?.loading.then(({ url }) => URL.revokeObjectURL(url), () => {});
}
// Keeps the full-size images within IMAGE_BYTES, the least recently used out first. The image of the current slide stays, which is the
// only one that the page shows by its URL, and so do the one that has just arrived and those still on their way.
function trimImages(arrived) {
	let bytes = 0;
	for (const entry of images.values()) bytes += entry.bytes;
	const shown = `${layout.hash}|${current}`;
	for (const [key, entry] of [...images]) {
		if (bytes <= IMAGE_BYTES) return;
		if (key === shown || key === arrived || !entry.bytes) continue;
		bytes -= entry.bytes;
		dropImage(key);
	}
}
// Drops the full-size images and the thumbnails of every revision but this one.
function forgetImages(hash) {
	for (const key of [...images.keys()]) if (!key.startsWith(`${hash}|`)) dropImage(key);
	for (const [key, url] of [...thumbnails]) {
		if (key.startsWith(`${hash}|`)) continue;
		thumbnails.delete(key);
		URL.revokeObjectURL(url);
	}
}
// A small copy of a slide image for the slide list.
async function thumbnailOf(blob) {
	const bitmap = await createImageBitmap(blob);
	try {
		const scale = Math.min(1, THUMBNAIL_WIDTH / bitmap.width);
		const canvas = element('canvas');
		canvas.width = Math.max(1, Math.round(bitmap.width * scale));
		canvas.height = Math.max(1, Math.round(bitmap.height * scale));
		const context = canvas.getContext('2d');
		context.imageSmoothingQuality = 'high';
		context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
		const small = await new Promise((resolve, reject) => {
			canvas.toBlob(value => (value ? resolve(value) : reject(new Error('The thumbnail could not be made'))), 'image/webp', 0.9);
		});
		return URL.createObjectURL(small);
	} finally { bitmap.close(); }
}

const slideNumber = slideId => (layout?.slides.findIndex(slide => slide.id === slideId) ?? -1) + 1;
const slideOf = slideId => layout?.slides.find(slide => slide.id === slideId);
// A comment on the whole deck has no slide.
const deckWide = comment => comment.slide_id === null;
const typeName = type => TEXT.types[type] ?? type;
// IDs are unique within a layer only: the slide and its master may both hold a "logo".
const elementOf = (slide, id, layer) => slide?.elements.find(entry => entry.id === id && entry.layer === (layer ?? 'slide'));
const targetable = () => Boolean(layout) && shownImage === `${layout.hash}|${current}`;
function describeElement(item) {
	const layer = TEXT.layers[String(item.layer ?? '').split(':')[0]];
	if (japanese) return `${typeName(item.type)}${item.label ? `「${item.label}」` : ''}${layer ? `（${layer}）` : ''}`;
	return `${typeName(item.type)}${item.label ? ` "${item.label}"` : ''}${layer ? ` (${layer})` : ''}`;
}
function place(box, frame) {
	box.style.left = `${(frame.x / layout.width) * 100}%`;
	box.style.top = `${(frame.y / layout.height) * 100}%`;
	box.style.width = `${(frame.width / layout.width) * 100}%`;
	box.style.height = `${(frame.height / layout.height) * 100}%`;
	box.hidden = false;
}
// The elements under a point: the deepest first, and among those the smallest, since a large frame usually lies behind small ones. Along a
// side shorter than twice the slop, a frame is hit within the slop of its middle: a straight connector has a frame a fraction of a pixel
// high under its stroke. The frame itself, as the page draws and names it, stays as it is.
function elementsAt(slide, x, y, slop = 0) {
	const near = (value, start, length) => (length >= 2 * slop ? value >= start && value <= start + length : Math.abs(value - start - length / 2) <= slop);
	return slide.elements
		.filter(item => near(x, item.x, item.width) && near(y, item.y, item.height))
		.sort((left, right) => right.depth - left.depth || left.width * left.height - right.width * right.height);
}
// HIT_SLOP screen pixels in the units of the slide.
const slopOf = () => (HIT_SLOP * layout.width) / Math.max(1, $('stage').getBoundingClientRect().width);
function pointOf(event) {
	const rect = $('stage').getBoundingClientRect();
	return {
		x: Math.min(layout.width, Math.max(0, ((event.clientX - rect.left) / rect.width) * layout.width)),
		y: Math.min(layout.height, Math.max(0, ((event.clientY - rect.top) / rect.height) * layout.height)),
	};
}

function visible(comment) {
	if (statusFilter === 'active') return comment.status !== 'resolved';
	return statusFilter === 'all' || comment.status === statusFilter;
}

function renderHeader() {
	document.title = `${deckState.title || 'AISlide'} – ${TEXT.app}`;
	$('deck-title').textContent = deckState.title;
	$('revision').textContent = TEXT.revision(deckState.revision);
	// A finished review stays finished while the deck shows the revision that the user finished it on and no new request came.
	const finished = Boolean(deckState.finished);
	$('ai-state').textContent = finished ? TEXT.reviewFinished : deckState.ai_waiting ? TEXT.aiWaiting : TEXT.aiIdle;
	$('ai-state').classList.toggle('waiting', !finished && deckState.ai_waiting);
	$('ai-state').classList.toggle('finished', finished);
	const open = comments.filter(comment => comment.status === 'open').length;
	$('send').textContent = TEXT.send(open);
	$('send').disabled = open === 0;
	renderFinish();
	$('storage').textContent = deckState.save_error ? TEXT.saveError(deckState.save_error) : deckState.saved_to ? TEXT.savedTo(deckState.saved_to) : TEXT.memoryOnly;
	$('storage').classList.toggle('error', Boolean(deckState.save_error));
}
// Finish review is for when nothing is left to send: open comments go to the AI, or are resolved or deleted, first. It also waits until the
// stage shows the image of the current slide in the revision of the page: the user finishes what they have looked at, not a revision whose
// image is still loading or could not be drawn.
function renderFinish() {
	const open = comments.some(comment => comment.status === 'open');
	$('finish').disabled = !deckState || open || Boolean(deckState.finished) || finishing || !targetable();
}

function renderSlides() {
	const list = $('slides');
	// A new revision draws the list again, scrolled where it was.
	const nav = $('slides-nav');
	const scrolled = [nav.scrollTop, list.scrollLeft];
	list.replaceChildren();
	layout.slides.forEach((slide, index) => {
		const button = element('button', { className: 'thumb', attributes: { type: 'button', 'aria-label': TEXT.slideHeading(index + 1, slide.title) } }, [
			element('img', { attributes: { alt: '', draggable: 'false' } }),
			element('span', { className: 'number', text: String(index + 1) }),
			element('span', { className: 'count' }),
		]);
		button.querySelector('img').style.aspectRatio = `${layout.width} / ${layout.height}`;
		if (index === current) button.setAttribute('aria-current', 'true');
		button.addEventListener('click', () => showSlide(index));
		list.append(element('li', {}, [button]));
	});
	[nav.scrollTop, list.scrollLeft] = scrolled;
	updateCounts();
	loadThumbnails();
}
function updateCounts() {
	layout.slides.forEach((slide, index) => {
		const badge = $('slides').children[index]?.querySelector('.count');
		if (!badge) return;
		const count = comments.filter(comment => comment.slide_id === slide.id && comment.status !== 'resolved').length;
		badge.textContent = count ? String(count) : '';
		badge.hidden = count === 0;
	});
}
async function loadThumbnails() {
	const run = ++thumbnailRun;
	const hash = layout.hash;
	thumbnailsLoading = true;
	thumbnailsMissed = false;
	for (let index = 0; index < layout.slides.length; index += 1) {
		const key = `${hash}|${index}`;
		try {
			if (!thumbnails.has(key)) {
				const { blob } = await imageFor(index);
				if (run !== thumbnailRun) return;
				const url = await thumbnailOf(blob);
				if (run !== thumbnailRun) { URL.revokeObjectURL(url); return; }
				thumbnails.set(key, url);
			}
			const image = $('slides').children[index]?.querySelector('img');
			if (image && image.getAttribute('src') !== thumbnails.get(key)) image.src = thumbnails.get(key);
		} catch (error) {
			if (run !== thumbnailRun) return;
			if (error.status === 409 || error.status === 503) thumbnailsMissed = true;
		}
	}
	thumbnailsLoading = false;
}

// reread: the page shows its slide as a new revision has it, or the slide in its place when that one is gone.
async function showSlide(index, reread = false) {
	if (!layout?.slides.length) return;
	current = Math.max(0, Math.min(layout.slides.length - 1, index));
	const slide = layout.slides[current];
	const moved = slide.id !== currentSlideId;
	currentSlideId = slide.id;
	$('position').textContent = TEXT.position(current + 1, layout.slides.length);
	$('slide-title').textContent = slide.title;
	$('previous').disabled = current === 0;
	$('next').disabled = current === layout.slides.length - 1;
	$('stage').style.aspectRatio = `${layout.width} / ${layout.height}`;
	$('slide-image').alt = TEXT.slideImage(current + 1);
	for (const [position, item] of [...$('slides').children].entries()) {
		const button = item.querySelector('button');
		if (position === current) { button.setAttribute('aria-current', 'true'); revealThumbnail(button); }
		else button.removeAttribute('aria-current');
	}
	$('hover-box').hidden = true;
	$('focus-box').hidden = true;
	if (draft) showDraftTarget();
	renderPins();
	// A new revision leaves the cards as they are while the user is in the form of a comment, so that the typing goes on, also when the slide
	// shown is gone. They are drawn again when the form closes, or at the first poll after the user left it.
	if ((moved && !reread) || !typingInForm()) renderComments();
	else cardsWait = true;
	await loadSlideImage();
}
// Brings the thumbnail of the current slide into view within the slide list only. scrollIntoView would scroll the page too, which on a
// narrow screen takes the user away from a comment being typed whenever a new revision arrives.
function revealThumbnail(button) {
	for (const box of [$('slides-nav'), $('slides')]) {
		const outer = box.getBoundingClientRect();
		const inner = button.getBoundingClientRect();
		if (inner.top < outer.top) box.scrollTop -= outer.top - inner.top;
		else if (inner.bottom > outer.bottom) box.scrollTop += inner.bottom - outer.bottom;
		if (inner.left < outer.left) box.scrollLeft -= outer.left - inner.left;
		else if (inner.right > outer.right) box.scrollLeft += inner.right - outer.right;
	}
}
// The image of the current slide. The image of another slide or revision leaves the stage, which takes no clicks until this one has
// loaded and decoded. If it cannot be shown, the stage says so, still takes no clicks, and offers to load it again.
async function loadSlideImage() {
	const hash = layout.hash;
	const slide = layout.slides[current];
	const key = `${hash}|${current}`;
	if (shownImage === key) return;
	// Only the last load counts: one that a later load, another slide or another revision has overtaken changes nothing.
	const run = ++imageRun;
	const overtaken = () => run !== imageRun || layout.hash !== hash || currentSlideId !== slide.id;
	const image = $('slide-image');
	const stage = $('stage');
	shownImage = null;
	stageState = 'loading';
	renderFinish();
	image.hidden = true;
	stage.classList.remove('failed');
	stage.classList.add('waiting');
	stageNote(TEXT.loading);
	try {
		const { url } = await imageFor(current);
		if (overtaken()) return;
		image.src = url;
		await image.decode();
		if (overtaken()) return;
		image.hidden = false;
		shownImage = key;
		stageState = 'shown';
		renderFinish();
		stage.classList.remove('waiting');
		stageNote(null);
	} catch (error) {
		if (overtaken()) return;
		// The deck changed while the image was on its way. The next poll loads the image of the revision that it finds: a new one, or this
		// one again if the deck has come back to it or the server dropped the image when the revision changed without a change of content.
		if (error.status === 409) { stageState = 'stale'; return; }
		// Trying again fetches the image anew, also when it was fetched but could not be decoded.
		dropImage(key);
		stageState = 'failed';
		stage.classList.remove('waiting');
		stage.classList.add('failed');
		stageNote(`${TEXT.renderFailed} ${error.name === 'TimeoutError' ? TEXT.imageTimeout : error.message}`, true);
	}
}
function stageNote(message, retry = false) {
	$('stage-message').textContent = message ?? '';
	$('stage-retry').hidden = !retry;
	$('stage-note').hidden = message === null;
}

function pinFrame(comment, slide) {
	const item = comment.element_id ? elementOf(slide, comment.element_id, comment.element_layer) : undefined;
	return pointNow(comment, item) ?? (item ? { x: item.x + 6, y: item.y + 6 } : null);
}
function renderPins() {
	const pins = $('pins');
	pins.replaceChildren();
	const slide = layout.slides[current];
	for (const comment of comments) {
		if (comment.slide_id !== slide.id || !visible(comment)) continue;
		const at = pinFrame(comment, slide);
		if (!at) continue;
		const pin = element('button', { className: `pin status-${comment.status}`, text: String(comment.number), attributes: { type: 'button', 'aria-label': `#${comment.number} ${TEXT.statuses[comment.status]}` } });
		pin.style.left = `${(at.x / layout.width) * 100}%`;
		pin.style.top = `${(at.y / layout.height) * 100}%`;
		pin.addEventListener('click', event => { event.stopPropagation(); focusComment(comment.id); });
		pin.addEventListener('mouseenter', () => highlight(comment));
		pin.addEventListener('mouseleave', () => { $('focus-box').hidden = true; });
		pins.append(pin);
	}
	const drawn = draft && draft.slideId === slide.id ? draftPoint(slide) : null;
	if (drawn) {
		const pin = element('span', { className: 'pin draft', text: '+' });
		pin.style.left = `${(drawn.x / layout.width) * 100}%`;
		pin.style.top = `${(drawn.y / layout.height) * 100}%`;
		pins.append(pin);
	}
}
// Frames what a comment is about, as the page last read the comment: while its card waits for the user, the names in the card may stand for
// something else by now.
function highlight({ id }) {
	const slide = layout.slides[current];
	const comment = comments.find(entry => entry.id === id);
	const item = comment?.slide_id === slide.id && comment.element_id ? elementOf(slide, comment.element_id, comment.element_layer) : undefined;
	if (item) place($('focus-box'), item); else $('focus-box').hidden = true;
}
function focusComment(id) {
	if (scope === 'slide') {
		const comment = comments.find(entry => entry.id === id);
		if (comment && comment.slide_id !== currentSlideId) { const index = slideNumber(comment.slide_id) - 1; if (index >= 0) showSlide(index); }
	}
	const card = $('comments').querySelector(`[data-id="${id}"]`);
	if (!card) return;
	card.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
	card.classList.remove('flash');
	void card.offsetWidth;
	card.classList.add('flash');
}

// Part presets. A request of the user may carry up to partList.max presets of part_catalog, chosen in the gallery from their sample pictures;
// its text says what to do with them. Asked for candidates, the AI answers with suggestions, which the user ticks and attaches to a reply.
function loadParts() {
	if (partList !== null) return Promise.resolve(partList);
	partListLoading ??= json('/parts').then(list => {
		partList = { max: list.max_per_request, presets: new Map(list.presets.map(preset => [preset.id, preset])), order: list.presets };
		return partList;
	}, error => {
		partListLoading = null;
		if (error.code !== 'parts_unavailable') throw error;
		partList = false;
		return partList;
	});
	return partListLoading;
}
// The list is read once the page has the deck, so that the presets of the requests show their names. Until it is read, they show their IDs.
function preloadParts() {
	partsAskedAt = Date.now();
	loadParts().then(() => {
		renderComposerParts();
		if (!typingInForm()) renderComments();
	}, () => { /* Tried again later. */ });
}
const partsMax = () => partList?.max ?? 3;
const categoryOf = preset => (japanese ? CATEGORY_JA[preset.category] : undefined) ?? preset.category_name ?? preset.category;
function partLabel(id) {
	const preset = partList ? partList.presets.get(id) : undefined;
	return { name: preset?.name ?? id, category: preset ? categoryOf(preset) : '' };
}
// The presets of the last request of the user, which an edit of the request starts from, as its text does.
const lastRequestParts = comment => [...comment.thread].reverse().find(entry => entry.author === 'user')?.parts ?? [];
// Two lists of presets are the same when they name the same presets in the same order, the order that a request keeps.
const sameParts = (left = [], right = []) => left.length === right.length && left.every((id, index) => id === right[index]);

function sampleOf(id) {
	let loading = partSamples.get(id);
	if (!loading) {
		loading = call(`/parts/${id.split('/').map(encodeURIComponent).join('/')}`, { timeout: IMAGE_TIMEOUT_MS })
			.then(response => response.blob())
			.then(blob => URL.createObjectURL(blob));
		partSamples.set(id, loading);
		// A sample that did not come is asked for again the next time it is shown.
		loading.catch(() => { if (partSamples.get(id) === loading) partSamples.delete(id); });
	}
	return loading;
}
// The sample picture of a preset, labelled as a sample. It loads now, or once it comes into view (lazy).
function sampleFrame(id, lazy = false) {
	const frame = element('span', { className: 'sample loading', attributes: { 'data-preset': id } }, [
		element('img', { attributes: { alt: '', draggable: 'false' } }),
		element('span', { className: 'sample-tag', text: TEXT.sample }),
	]);
	if (lazy) sampleObserver.observe(frame); else showSample(frame);
	return frame;
}
function showSample(frame) {
	sampleOf(frame.dataset.preset).then(url => {
		frame.querySelector('img').src = url;
		frame.classList.remove('loading');
	}, () => {
		frame.classList.remove('loading');
		frame.replaceChildren(element('span', { className: 'sample-failed', text: TEXT.sampleFailed }));
	});
}
function partChip(id, remove) {
	const { name, category } = partLabel(id);
	const chip = element('li', { className: 'chip', attributes: { title: id } }, [
		element('span', { className: 'chip-name', text: name }),
		category ? element('span', { className: 'chip-category', text: category }) : null,
	]);
	if (remove) {
		const button = actionButton('×', remove, 'chip-remove');
		button.setAttribute('aria-label', TEXT.removePart(name));
		chip.append(button);
	}
	return chip;
}
// A preset in a thread: its sample, names and, for a suggestion, the reason of the AI. The suggestions of the latest answer take a tick.
function partFigure(id, { reason, pickable = false, picked = false, onPick } = {}) {
	const { name, category } = partLabel(id);
	const text = element('span', { className: 'figure-text' }, [
		element('span', { className: 'figure-name', text: name }),
		category ? element('span', { className: 'figure-category', text: category }) : null,
		reason ? element('span', { className: 'figure-reason', text: reason }) : null,
	]);
	if (!pickable) return element('li', { className: 'part-figure', attributes: { title: id } }, [sampleFrame(id), text]);
	const box = element('input', { attributes: { type: 'checkbox', 'aria-label': TEXT.pickSuggestion(name) } });
	box.checked = picked;
	box.addEventListener('change', () => onPick(box.checked));
	return element('li', { className: 'part-figure pickable', attributes: { title: id } }, [element('label', {}, [box, sampleFrame(id), text])]);
}
// The suggestions of an answer of the AI. Those of the latest answer to a comment that waits for the user can be ticked and sent with a
// reply; earlier ones, and those of a comment that is open again, are only shown.
function suggestionsOf(comment, entry, latest) {
	const pickable = latest && comment.status !== 'open' && !deleting.has(comment.id) && partList !== false;
	const offered = entry.suggestions.map(item => item.preset_id);
	const ticked = () => offered.filter(id => picks.get(comment.id)?.has(id));
	let reply;
	const list = element('ul', { className: 'part-figures suggestions', attributes: { 'aria-label': TEXT.suggested } }, entry.suggestions.map(({ preset_id, reason }) => partFigure(preset_id, {
		reason, pickable, picked: Boolean(picks.get(comment.id)?.has(preset_id)),
		onPick: on => {
			const set = picks.get(comment.id) ?? new Set();
			if (on) set.add(preset_id); else set.delete(preset_id);
			picks.set(comment.id, set);
			reply.disabled = ticked().length === 0;
		},
	})));
	if (!pickable) return list;
	reply = actionButton(TEXT.useSuggested, () => replyWithPicks(comment, ticked()), 'primary');
	reply.disabled = ticked().length === 0;
	return element('div', { className: 'suggestion-box' }, [list, element('div', { className: 'actions' }, [reply])]);
}
// The ticked suggestions go to the reply: a new one, with a few words that the user may change, or the one being written, up to the limit.
// The card may be older than the comment, as the cards wait while the user types in another form: a comment that was asked again
// meanwhile, from another tab, takes no reply. Rather than open its edit without the presets, the page draws its card as it is now and
// tells the user.
function replyWithPicks(comment, chosen) {
	if (!chosen.length) return;
	const now = comments.find(entry => entry.id === comment.id);
	if (now && formMode(now) !== 'reopen' && editing?.id !== comment.id) {
		picks.delete(comment.id);
		redrawCard(comment.id);
		notice(TEXT.suggestionsReopened);
		return;
	}
	if (editing?.id === comment.id) {
		const merged = [...new Set([...(editing.parts ?? []), ...chosen])];
		if (merged.length > partsMax()) notice(TEXT.partsMax(partsMax()));
		editing.parts = merged.slice(0, partsMax());
		editing.fresh = true;
		redrawCard(comment.id);
		return;
	}
	startEditing(comment, { parts: chosen, text: TEXT.useSuggestedText });
}
// What a form of a request offers for presets: those chosen, which the user can take away, the gallery, and a request for candidates, which
// the text of the form asks for. owner is the form, which holds the presets (owner.parts); redraw() draws its presets again.
function partTools(owner, area, redraw) {
	const chips = owner.parts.length ? element('ul', { className: 'part-chips', attributes: { 'aria-label': TEXT.attached } }, owner.parts.map(id => partChip(id, () => {
		owner.parts = owner.parts.filter(item => item !== id);
		redraw();
	}))) : null;
	const pick = actionButton(TEXT.pickParts, () => openGallery(owner), 'quiet');
	const ask = actionButton(TEXT.askParts, () => {
		if (!area.value.includes(TEXT.askPartsText)) {
			const typed = area.value.trimEnd();
			area.value = typed ? `${typed}\n${TEXT.askPartsText}` : TEXT.askPartsText;
			area.dispatchEvent(new Event('input'));
		}
		area.focus();
		area.setSelectionRange(area.value.length, area.value.length);
	}, 'quiet');
	return [chips, element('div', { className: 'actions part-actions' }, [pick, ask])].filter(Boolean);
}
function renderComposerParts() {
	const box = $('composer-parts');
	box.hidden = !draft || partList === false;
	if (box.hidden) { box.replaceChildren(); return; }
	box.replaceChildren(...partTools(draft, $('composer-text'), renderComposerParts));
}

// The gallery: the categories of the catalog by family, the presets of one category or of a search, with their samples, and the presets
// chosen so far. Attach hands them to the form that holds the gallery (see gallery); Cancel and Escape change nothing.
function openGallery(owner) {
	const loading = { owner };
	galleryLoading = loading;
	loadParts().then(list => {
		if (galleryLoading !== loading) return;
		galleryLoading = null;
		if (!list) {
			notice(TEXT.partsUnavailable);
			renderComposerParts();
			if (!typingInForm()) renderComments();
			return;
		}
		// A form that the user closed meanwhile has no gallery.
		const { owner: holder } = loading;
		if (holder !== draft && holder !== editing) return;
		gallery = { owner: holder, base: [...holder.parts], chosen: holder.parts.filter(id => list.presets.has(id)), query: '' };
		galleryCategory = list.presets.get(gallery.chosen[0])?.category ?? galleryCategory ?? list.order[0]?.category;
		$('gallery-search').value = '';
		$('gallery-message').textContent = '';
		renderGallery();
		$('gallery').showModal();
	}, error => {
		if (galleryLoading !== loading) return;
		galleryLoading = null;
		notice(TEXT.partsLoadFailed(error.message));
	});
}
// Whether the gallery is open on a form, or is to open on it once the catalog is read: the form stays until the presets are attached or
// the gallery is cancelled.
const galleryHeldBy = form => Boolean(form) && (gallery?.owner === form || galleryLoading?.owner === form);
// The file picker holds the form that it is open on as the gallery does: a save, a deletion or a refusal that would close a form that holds
// nothing of the user leaves it open, or gives its place to another form, so that the files chosen meanwhile have a form to go to.
const pickerHeldBy = form => Boolean(form) && pickerOwner === form;
const heldOpen = form => galleryHeldBy(form) || pickerHeldBy(form);
// Attach, Cancel and Escape close the gallery at once: the close event of the dialog comes later, and a save that comes back meanwhile is
// to find the gallery closed. Returns the gallery as it was.
function closeGallery() {
	const shown = gallery;
	gallery = null;
	sampleObserver.disconnect();
	if ($('gallery').open) $('gallery').close();
	return shown;
}
// The form `to` took the place of the form `from` while the gallery was open on it, or was to open on it: the gallery goes to `to`. So do
// the file picker and the images on their way to `from` (holderOf).
function handGallery(from, to) {
	if (!from || !to) return;
	if (gallery?.owner === from) gallery.owner = to;
	if (galleryLoading?.owner === from) galleryLoading.owner = to;
	if (pickerOwner === from) pickerOwner = to;
	if (from !== to) forwarded.set(from, to);
}
// Attach: the form that holds the gallery gets the presets chosen in it and loses those that the user took away in it. A preset that the
// gallery shows chosen goes to the form even when the form lost it after the gallery opened, as when a refused save started the form again
// from the comment as it is now (keepDraft). Presets that the form took in after the gallery opened stay: those of the new comment that
// the form of a deleted comment moved to, or of a request asked again without a reply. The IDs of those beyond the limit are written in
// the text (listOverflow). Presets go nowhere unsaid: when no form holds the gallery any more, the page says so.
function attachParts({ owner, base, chosen }) {
	if (owner !== draft && owner !== editing) {
		notice(TEXT.partsNotAttached);
		return;
	}
	const kept = (owner.parts ?? []).filter(id => !base.includes(id) || chosen.includes(id));
	const merged = [...new Set([...kept, ...chosen])];
	const overflow = merged.slice(partsMax());
	owner.parts = merged.slice(0, partsMax());
	if (owner === draft) {
		if (overflow.length) $('composer-text').value = listOverflow($('composer-text').value, overflow);
		renderComposerParts();
	} else {
		if (overflow.length) owner.text = listOverflow(owner.text ?? '', overflow);
		owner.fresh = true;
		redrawCard(owner.id);
	}
	if (overflow.length) notice(TEXT.partsOverflow(partsMax()));
}
// Presets beyond the limit are not dropped: the IDs of those that do not fit are written at the end of the text, where the user sees them
// and can choose them again. An ID that the text names already is not written again.
function listOverflow(text, ids) {
	const unlisted = ids.filter(id => !text.includes(id));
	if (!unlisted.length) return text;
	return text.trim() ? `${text.trimEnd()}\n${TEXT.partsList(unlisted)}` : TEXT.partsList(unlisted);
}
function renderGallery() {
	const families = new Map();
	for (const preset of partList.order) {
		if (!families.has(preset.family)) families.set(preset.family, new Map());
		const categories = families.get(preset.family);
		if (!categories.has(preset.category)) categories.set(preset.category, { preset, count: 0 });
		categories.get(preset.category).count += 1;
	}
	const nav = $('gallery-nav');
	nav.replaceChildren();
	for (const [family, categories] of families) {
		nav.append(element('h3', { className: 'gallery-family', text: TEXT.families[family] ?? family }));
		nav.append(element('ul', {}, [...categories].map(([category, { preset, count }]) => {
			const button = actionButton(categoryOf(preset), () => {
				galleryCategory = category;
				gallery.query = '';
				$('gallery-search').value = '';
				renderGalleryMain();
			}, 'gallery-category');
			button.dataset.category = category;
			button.append(element('span', { className: 'gallery-category-count', text: String(count) }));
			return element('li', {}, [button]);
		})));
	}
	renderGalleryMain();
	renderGalleryChosen();
}
function renderGalleryMain() {
	sampleObserver.disconnect();
	const terms = gallery.query.trim().toLowerCase().split(/\s+/).filter(Boolean);
	const searching = terms.length > 0;
	const matches = searching
		? partList.order.filter(preset => {
			const words = [preset.id, preset.name, preset.category_name, CATEGORY_JA[preset.category] ?? '', TEXT.families[preset.family] ?? ''].join(' ').toLowerCase();
			return terms.every(term => words.includes(term));
		})
		: partList.order.filter(preset => preset.category === galleryCategory);
	for (const button of $('gallery-nav').querySelectorAll('.gallery-category')) button.setAttribute('aria-pressed', String(!searching && button.dataset.category === galleryCategory));
	const first = matches[0];
	$('gallery-heading').textContent = searching ? TEXT.searchResults(matches.length) : !first ? '' : japanese ? `${categoryOf(first)}（${first.category_name}）` : first.category_name;
	$('gallery-grid').replaceChildren(...matches.map(preset => {
		const button = element('button', { className: 'part-card', attributes: { type: 'button', 'data-id': preset.id, ...(preset.use_when ? { title: preset.use_when } : {}) } }, [
			sampleFrame(preset.id, true),
			element('span', { className: 'part-card-name', text: preset.name }),
			element('span', { className: 'part-card-meta', text: searching ? `${categoryOf(preset)} · ${preset.id}` : preset.id }),
		]);
		button.addEventListener('click', () => togglePart(preset.id));
		markCard(button);
		return element('li', {}, [button]);
	}));
	$('gallery-empty').hidden = matches.length > 0;
	$('gallery-main').scrollTop = 0;
}
function markCard(button) {
	const chosen = gallery.chosen.includes(button.dataset.id);
	button.setAttribute('aria-pressed', String(chosen));
	button.classList.toggle('full', !chosen && gallery.chosen.length >= partsMax());
}
function togglePart(id) {
	$('gallery-message').textContent = '';
	if (gallery.chosen.includes(id)) gallery.chosen = gallery.chosen.filter(item => item !== id);
	else if (gallery.chosen.length >= partsMax()) { $('gallery-message').textContent = TEXT.partsMax(partsMax()); return; }
	else gallery.chosen = [...gallery.chosen, id];
	for (const button of $('gallery-grid').querySelectorAll('.part-card')) markCard(button);
	renderGalleryChosen();
}
function renderGalleryChosen() {
	$('gallery-count').textContent = TEXT.picked(gallery.chosen.length, partsMax());
	$('gallery-picked').replaceChildren(...gallery.chosen.map(id => partChip(id, () => togglePart(id))));
}

// Images (see uploads). What the server takes, from the state of the deck.
const attachmentLimits = () => deckState?.attachment_limits ?? { max: 3, bytes: 1048576, svg_bytes: 262144, dimension: 1568, file_bytes: 20971520 };
const imagesMax = () => attachmentLimits().max;
// Images go with the first request of a comment, while the AI has not answered it: an edit of that request changes them. A later request,
// a reply, carries none.
const acceptsImages = comment => comment.status === 'open' && comment.thread.length === 1;
const requestImages = comment => (comment.thread.length === 1 ? comment.thread[0].attachments ?? [] : []);
// Images stand in the order in which the user attached them (order), however long each is on its way: this one goes behind those attached
// before it. The images of a request that is saved already have no number, and come first.
const withImage = (images, image) => {
	const at = images.findLastIndex(item => (item.order ?? 0) < image.order) + 1;
	return [...images.slice(0, at), image, ...images.slice(at)];
};
const sameImages = (left = [], right = []) => left.length === right.length && left.every((image, index) => image.id === right[index]?.id);
// The images that a form took in and no comment holds yet: those that it did not start with.
const newImages = form => (form?.attachments ?? []).filter(image => !(form.originalAttachments ?? []).some(item => item.id === image.id));
// The images that the forms of this page hold and that wait on the server for their comment, named in each read of the state: the server
// keeps them while a page names them, and an upload in another tab does not take their place.
function holdingQuery() {
	const held = [draft, editing].flatMap(form => newImages(form).map(image => image.id));
	return held.length ? `?holding=${held.map(encodeURIComponent).join(',')}` : '';
}
// The form that holds the images attached to `owner` now: owner, or the form that took its place, while it is open.
function holderOf(owner) {
	let form = owner;
	for (let next = forwarded.get(form); next; next = forwarded.get(form)) form = next;
	return form && (form === draft || form === editing) ? form : undefined;
}
const uploadsOf = form => [...uploads].filter(upload => holderOf(upload.owner) === form);
// Whether a form takes images now: the composer, and the edit of a first request.
const takesImages = form => form === draft || (form === editing && form.mode === 'edit' && acceptsImages(comments.find(entry => entry.id === form.id) ?? form.comment));
// Images uploaded for a form that lets them go unsaved are dropped from the server; it would drop them later anyway.
function discardImages(images) {
	for (const image of images) call(`/attachments/${image.id}`, { method: 'POST', body: { action: 'discard' } }).catch(() => {});
	pruneAttachmentUrls();
}

// Full paths of image files written in a text: C:\...\name.png (or with /) and /folder/.../name.png. A path with spaces, of either kind, is
// written in quotes, as Copy as path gives it, or in 「」. A drive starts a path wherever it stands, as in 画像はC:\logo.png; a path from the
// root starts after a space, a mark or a bracket, never within a word of any script, and names a folder before the file, as a / within a
// word belongs to a relative path or to a path that a space cuts (素材/logo.png, /Users/me/写真 フォルダ/ロゴ.png), and /logo.png or
// /ロゴ.png read from them could be another image of this machine. The extension ends a path unless a Latin letter, a digit or another
// extension follows it, or the word goes on to a / or a \ as the name of a folder does (C:\pics\logo.png版\new.png); a letter of another
// script ends it, as a particle does.
const IMAGE_PATH = /["「]((?:[A-Za-z]:[\\/]|\/)[^"」\r\n]*?\.(?:png|jpe?g|gif|webp|svg))["」]|(?<![\w\\/:])([A-Za-z]:[\\/][^\s"「」<>|?*]*?\.(?:png|jpe?g|gif|webp|svg))(?![A-Za-z0-9_-]|\.[A-Za-z0-9]|[\p{L}\p{M}\p{N}_.~-]*[\\/])|(?<![\p{L}\p{M}\p{N}_\\/:.~-])(\/[^\s"「」<>|?*:/]+\/[^\s"「」<>|?*:]*?\.(?:png|jpe?g|gif|webp|svg))(?![A-Za-z0-9_-]|\.[A-Za-z0-9]|[\p{L}\p{M}\p{N}_.~-]*\/)/giu;
// The paths of the kind that the server reads (path_style): from the drive on Windows and from the root elsewhere, as no other can be read
// there. Until the page knows it, both kinds.
function imagePaths(text) {
	const style = deckState?.path_style;
	const found = [];
	for (const match of text.matchAll(IMAGE_PATH)) {
		const path = match[1] ?? match[2] ?? match[3];
		if (style && (style === 'windows') !== /^[A-Za-z]:/.test(path)) continue;
		if (!found.includes(path)) found.push(path);
	}
	return found;
}
// The paths of images that the user writes in the text of a form are read once the typing pauses, and at the latest when the form is
// sent. Those that the text of the form started with are not, as an edit starts from the text of the request (their images are attached
// already, or were taken away), nor are those tried before in the form.
function schedulePaths(owner, area) {
	clearTimeout(pathTimers.get(owner));
	pathTimers.set(owner, setTimeout(() => attachPaths(owner, area.value), 600));
}
function attachPaths(owner, text) {
	clearTimeout(pathTimers.get(owner));
	const form = holderOf(owner);
	if (!form || !takesImages(form)) return;
	form.triedPaths ??= new Set();
	const known = new Set(imagePaths(form.original ?? ''));
	const fresh = imagePaths(text).filter(path => !known.has(path) && !form.triedPaths.has(path));
	for (const path of fresh) form.triedPaths.add(path);
	if (fresh.length) attachImages(form, fresh.map(path => ({ name: path.split(/[\\/]/).at(-1), path })));
}
// Before a form is sent, the paths written in the text that it sends are read and the images on their way are waited for: they go with it.
// text() gives that text as it is now, so that the paths that the user writes meanwhile are read too: the wait ends when the text names no
// path not tried yet and no image is on its way. Returns why the images that did not come meanwhile did not (form.missed, see imageMissed):
// the save stops on them once, as its own notice would take the place of theirs at once, and the user sends again without them. An image
// that failed before the save was shown failing while the user could still act on it.
async function settleImages(form, text) {
	form.missed = [];
	try {
		for (;;) {
			attachPaths(form, text());
			const waiting = uploadsOf(form);
			if (!waiting.length) return form.missed;
			await Promise.allSettled(waiting.map(upload => upload.promise));
		}
	} finally { delete form.missed; }
}
// Says why an image did not come: it failed, did not fit, or came to a form that takes no images any more, as when a poll reads the answer
// of the AI meanwhile. A form that waits to be sent keeps the reason too (settleImages).
function imageMissed(form, reason) {
	notice(reason);
	form?.missed?.push(reason);
}

// Attaches images to a form, each converted and uploaded on its own, up to the room left in the form. sources are { name, blob } for a file
// that the page has, and { name, path } for a file that the server reads from a path written in the text.
function attachImages(owner, sources) {
	const form = holderOf(owner);
	if (!form || !takesImages(form)) { imageMissed(form, form ? TEXT.imagesClosed : TEXT.imagesNotAttached); return; }
	const room = imagesMax() - form.attachments.length - uploadsOf(form).length;
	if (sources.length > room) imageMissed(form, TEXT.imagesMax(imagesMax()));
	for (const source of sources.slice(0, Math.max(0, room))) {
		const upload = { owner: form, name: source.name, order: ++imagesAttached };
		upload.promise = uploadImage(upload, source).finally(() => {
			uploads.delete(upload);
			redrawImages(upload.owner);
		});
		uploads.add(upload);
	}
	redrawImages(form);
}
async function uploadImage(upload, source) {
	try {
		const blob = source.blob ?? await (await call('/files', { method: 'POST', body: { path: source.path }, timeout: IMAGE_TIMEOUT_MS })).blob();
		const prepared = await prepareImage(blob, source.name);
		const { attachment } = await json('/attachments', { method: 'POST', body: prepared.body, timeout: IMAGE_TIMEOUT_MS });
		attachmentUrls.set(attachment.id, Promise.resolve(URL.createObjectURL(prepared.shown)));
		// The form may have closed, or stopped taking images, while the image was on its way.
		const form = holderOf(upload.owner);
		if (!form || !takesImages(form)) { discardImages([attachment]); imageMissed(form, form ? TEXT.imagesClosed : TEXT.imagesNotAttached); return; }
		if (form.attachments.length >= imagesMax()) { discardImages([attachment]); imageMissed(form, TEXT.imagesMax(imagesMax())); return; }
		form.attachments = withImage(form.attachments, { ...attachment, order: upload.order });
	} catch (error) {
		const message = error.name === 'TimeoutError' ? TEXT.imageTimeout : error.code === 'attachments_waiting' ? TEXT.imagesWaiting : error.message;
		imageMissed(holderOf(upload.owner), source.path ? TEXT.pathFailed(source.path, message) : TEXT.imageFailed(source.name, message));
	}
}
// An attached image as the server takes it (attachment_limits): PNG or JPEG of at most `bytes`, scaled down to `dimension` pixels on its
// longest side, or an SVG image as it is, with a PNG preview. A photo becomes JPEG; another image (a WebP image, the first frame of a GIF
// image) becomes PNG, or JPEG on white when the PNG is too large. Drawing the image anew leaves out the metadata of the file too, such as
// where a photo was taken. Returns the body of the upload and the picture that the page shows (shown).
async function prepareImage(blob, name) {
	const limits = attachmentLimits();
	const head = new Uint8Array(await blob.slice(0, 512).arrayBuffer());
	// What the file holds tells an SVG image, which is text, from a picture, as the server tells them apart when it reads a path: not its
	// name or its type, which the name gives. A PNG image named .svg is a picture, and an SVG image named .png is SVG.
	if (new TextDecoder().decode(head).replace(/^\uFEFF/, '').trimStart().startsWith('<')) {
		if (blob.size > limits.svg_bytes) throw new Error(TEXT.svgTooLarge(Math.round(limits.svg_bytes / 1024)));
		const svg = await blob.text();
		const preview = await svgPreview(svg, limits);
		return { body: { name, mime_type: 'image/svg+xml', data: await base64Of(new Blob([svg])), preview: { mime_type: 'image/png', data: await base64Of(preview) } }, shown: preview };
	}
	let bitmap;
	try { bitmap = await createImageBitmap(blob); }
	catch { throw new Error(TEXT.imageUnsupported); }
	try {
		const encoded = await encodeImage(bitmap, bitmap.width, bitmap.height, limits, { photo: head[0] === 0xff && head[1] === 0xd8 });
		return { body: { name, mime_type: encoded.type, data: await base64Of(encoded) }, shown: encoded };
	} finally { bitmap.close(); }
}
// The PNG preview of an SVG image, drawn from a copy that gives the drawing its size in pixels and a view box (svgSized): browsers differ in
// the size that they give an SVG image without one of its own, and the drawing of an image without a view box does not scale with the
// image. A small image, such as an icon, is drawn larger, at 512 pixels on its longest side, so that the preview can be read.
async function svgPreview(svg, limits) {
	const sized = svgSized(svg);
	const longest = Math.max(sized.width, sized.height);
	const target = Math.min(limits.dimension, Math.max(longest, 512));
	const width = Math.max(1, Math.round((sized.width * target) / longest));
	const height = Math.max(1, Math.round((sized.height * target) / longest));
	const url = URL.createObjectURL(new Blob([sized.text(width, height)], { type: 'image/svg+xml' }));
	try {
		const picture = new Image();
		picture.src = url;
		try { await picture.decode(); } catch { throw new Error(TEXT.imageUnsupported); }
		return await encodeImage(picture, width, height, limits, { pngOnly: true });
	} finally { URL.revokeObjectURL(url); }
}
// The size of an SVG image as its root element gives it, in pixels: width and height in absolute units, or one of them and the shape of the
// view box; with a view box alone, 1024 pixels on its longest side; without a view box, 300 × 150 pixels for what it does not give, as a
// browser shows it. text(width, height) gives the image drawn at that size: the root with that width and height and, without a view box,
// the box of what it shows at its own size, so that the drawing scales evenly. A text that is not an SVG image cannot be read.
const SVG_NAMESPACE = 'http://www.w3.org/2000/svg';
const SVG_UNITS = new Map([['', 1], ['px', 1], ['pt', 4 / 3], ['pc', 16], ['in', 96], ['cm', 96 / 2.54], ['mm', 96 / 25.4], ['q', 96 / 101.6]]);
function svgLength(value) {
	const match = /^\s*\+?((?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)([a-z]*)\s*$/i.exec(value ?? '');
	const length = match ? Number(match[1]) * (SVG_UNITS.get(match[2].toLowerCase()) ?? Number.NaN) : Number.NaN;
	return length > 0 && Number.isFinite(length) ? length : undefined;
}
function svgSized(svg) {
	const parsed = new DOMParser().parseFromString(svg, 'image/svg+xml');
	const root = parsed.documentElement;
	if (root?.namespaceURI !== SVG_NAMESPACE || root.localName !== 'svg' || parsed.getElementsByTagName('parsererror').length) throw new Error(TEXT.imageUnsupported);
	const box = (root.getAttribute('viewBox') ?? '').trim().split(/[\s,]+/).map(Number);
	const ratio = box.length === 4 && box.every(Number.isFinite) && box[2] > 0 && box[3] > 0 ? box[2] / box[3] : undefined;
	let width = svgLength(root.getAttribute('width'));
	let height = svgLength(root.getAttribute('height'));
	if (ratio && !width && !height) [width, height] = ratio >= 1 ? [1024, 1024 / ratio] : [1024 * ratio, 1024];
	else if (ratio) { width ??= height * ratio; height ??= width / ratio; }
	else { width ??= 300; height ??= 150; }
	// A view box of numbers beyond what a size can be gives none.
	if (![width, height].every(value => Number.isFinite(value) && value > 0)) throw new Error(TEXT.imageUnsupported);
	return {
		width,
		height,
		text(drawnWidth, drawnHeight) {
			root.setAttribute('width', String(drawnWidth));
			root.setAttribute('height', String(drawnHeight));
			if (!ratio) root.setAttribute('viewBox', `0 0 ${width} ${height}`);
			return new XMLSerializer().serializeToString(parsed);
		},
	};
}
// Draws `source` at width × height within the limits: as PNG, or as JPEG for a photo or a PNG that is too large. An image that still does
// not fit is drawn smaller. pngOnly keeps PNG, as the preview of an SVG image is.
async function encodeImage(source, width, height, limits, { photo = false, pngOnly = false } = {}) {
	let scale = Math.min(1, limits.dimension / Math.max(width, height));
	for (let attempt = 0; attempt < 8; attempt += 1, scale *= 0.8) {
		const canvas = element('canvas');
		canvas.width = Math.max(1, Math.round(width * scale));
		canvas.height = Math.max(1, Math.round(height * scale));
		const context = canvas.getContext('2d');
		context.imageSmoothingQuality = 'high';
		if (!photo) {
			context.drawImage(source, 0, 0, canvas.width, canvas.height);
			const png = await canvasBlob(canvas, 'image/png');
			if (png.size <= limits.bytes) return png;
			if (pngOnly) continue;
		}
		// JPEG has no transparency: what is transparent becomes white.
		context.fillStyle = '#fff';
		context.fillRect(0, 0, canvas.width, canvas.height);
		context.drawImage(source, 0, 0, canvas.width, canvas.height);
		for (const quality of [0.9, 0.8, 0.7]) {
			const jpeg = await canvasBlob(canvas, 'image/jpeg', quality);
			if (jpeg.size <= limits.bytes) return jpeg;
		}
	}
	throw new Error(TEXT.imageTooLarge);
}
const canvasBlob = (canvas, type, quality) => new Promise((resolve, reject) => {
	canvas.toBlob(value => (value ? resolve(value) : reject(new Error(TEXT.imageUnsupported))), type, quality);
});
function base64Of(blob) {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () => resolve(String(reader.result).slice(String(reader.result).indexOf(',') + 1));
		reader.onerror = () => reject(reader.error ?? new Error(TEXT.imageUnsupported));
		reader.readAsDataURL(blob);
	});
}

// The picture of an image: one that this page uploaded, or one of a request, loaded once.
function attachmentUrl(id) {
	let loading = attachmentUrls.get(id);
	if (!loading) {
		loading = call(`/attachments/${id}`, { timeout: IMAGE_TIMEOUT_MS }).then(response => response.blob()).then(blob => URL.createObjectURL(blob));
		attachmentUrls.set(id, loading);
		loading.catch(() => { if (attachmentUrls.get(id) === loading) attachmentUrls.delete(id); });
	}
	return loading;
}
// Lets go of the pictures of images that the page holds no more, with their object URLs: an image that the user took away from a form or
// that went with a form closed unsaved, and the images of a request edited or a comment deleted. The comments of the last read, the open
// forms and the viewer hold images. It runs once the change that asked for it is done, as when a form lets go of its images and closes.
function pruneAttachmentUrls() {
	clearTimeout(pruneTimer);
	pruneTimer = setTimeout(() => {
		const held = new Set(comments.flatMap(comment => comment.thread.flatMap(entry => (entry.attachments ?? []).map(image => image.id))));
		for (const form of [draft, editing]) for (const image of [...(form?.attachments ?? []), ...(form?.originalAttachments ?? [])]) held.add(image.id);
		if ($('viewer').open && $('viewer-image').dataset.attachment) held.add($('viewer-image').dataset.attachment);
		for (const [id, loading] of attachmentUrls) {
			if (held.has(id)) continue;
			attachmentUrls.delete(id);
			loading.then(url => URL.revokeObjectURL(url), () => {});
		}
	}, 0);
}
function imageFrame(id) {
	const picture = element('img', { attributes: { alt: '', draggable: 'false' } });
	const frame = element('span', { className: 'image-frame loading' }, [picture]);
	attachmentUrl(id).then(url => { picture.src = url; frame.classList.remove('loading'); }, () => { frame.classList.remove('loading'); frame.classList.add('failed'); });
	return frame;
}
// What a form offers for images: those attached, each with its picture and a button that takes it away, those on their way, and the file
// picker. They are drawn again on their own (redrawImages), so that the text of the form keeps its caret while an image arrives. hint, in
// the composer, says how else images are attached.
function imageItems(owner, hint = false) {
	const loading = uploadsOf(owner);
	const chips = loading.reduce(withImage, owner.attachments).map(image => {
		if (loading.includes(image)) {
			return element('li', { className: 'image-chip', attributes: { title: image.name } }, [
				element('span', { className: 'image-frame loading' }),
				element('span', { className: 'image-name', text: TEXT.imageLoading(image.name) }),
			]);
		}
		const remove = actionButton('×', () => {
			owner.attachments = owner.attachments.filter(item => item.id !== image.id);
			if (!(owner.originalAttachments ?? []).some(item => item.id === image.id)) discardImages([image]);
			redrawImages(owner);
		}, 'chip-remove');
		remove.setAttribute('aria-label', TEXT.removeImage(image.name));
		return element('li', { className: 'image-chip', attributes: { title: image.name } }, [imageFrame(image.id), element('span', { className: 'image-name', text: image.name }), remove]);
	});
	const pick = actionButton(TEXT.pickImages, () => {
		pickerOwner = owner;
		$('image-picker').value = '';
		$('image-picker').click();
	}, 'quiet');
	pick.title = TEXT.attachHint(imagesMax());
	pick.disabled = owner.attachments.length + loading.length >= imagesMax();
	return [
		chips.length ? element('ul', { className: 'image-chips', attributes: { 'aria-label': TEXT.attachedImages } }, chips) : null,
		element('div', { className: 'actions image-actions' }, [pick, hint ? element('span', { className: 'image-hint', text: TEXT.attachHint(imagesMax()) }) : null]),
	].filter(Boolean);
}
function redrawImages(owner) {
	const form = holderOf(owner);
	if (form && form === draft) renderComposerImages();
	else if (form && form === editing) $('comments').querySelector(`li.card[data-id="${CSS.escape(form.id)}"] form.inline .image-tools`)?.replaceChildren(...imageItems(form));
}
function renderComposerImages() {
	const box = $('composer-images');
	box.hidden = !draft;
	box.replaceChildren(...(draft ? imageItems(draft, true) : []));
}
// The images of a request in its thread, each shown large on a click.
function imageFigures(images) {
	return element('ul', { className: 'image-thumbs', attributes: { 'aria-label': TEXT.attachedImages } }, images.map(image => {
		const button = element('button', { className: 'image-thumb', attributes: { type: 'button', title: image.name, 'aria-label': TEXT.imageView(image.name) } }, [imageFrame(image.id)]);
		button.addEventListener('click', () => {
			$('viewer-name').textContent = image.name;
			const picture = $('viewer-image');
			picture.removeAttribute('src');
			picture.alt = image.name;
			// The viewer holds the image that it shows (pruneAttachmentUrls).
			picture.dataset.attachment = image.id;
			attachmentUrl(image.id).then(url => { if (picture.dataset.attachment === image.id) picture.src = url; }, error => notice(TEXT.failed(error.message)));
			$('viewer').showModal();
		});
		return element('li', {}, [button, element('span', { className: 'image-name', text: image.name })]);
	}));
}
// Images pasted into the text of a form when the clipboard holds no text: a screenshot, or a copied image file. A paste that holds text,
// such as cells that a spreadsheet copies with a picture of them, pastes the text.
function pasteImages(owner, event) {
	const data = event.clipboardData;
	if (!data || data.getData('text/plain')) return;
	const files = [...data.files].filter(file => file.type.startsWith('image/') || /\.(?:png|jpe?g|gif|webp|svg)$/i.test(file.name));
	if (!files.length) return;
	event.preventDefault();
	attachImages(owner, files.map(file => ({ name: file.name || 'image.png', blob: file })));
}
// Files dropped on a form are attached to it; ownerOf names the form while it takes them. A file dropped anywhere else does nothing, rather
// than open in place of the page.
const hasFiles = event => [...(event.dataTransfer?.types ?? [])].includes('Files');
function dropZone(node, ownerOf) {
	node.addEventListener('dragover', event => {
		if (!hasFiles(event) || !ownerOf()) return;
		event.preventDefault();
		event.dataTransfer.dropEffect = 'copy';
		node.classList.add('dropping');
	});
	node.addEventListener('dragleave', event => { if (!node.contains(event.relatedTarget)) node.classList.remove('dropping'); });
	node.addEventListener('drop', event => {
		node.classList.remove('dropping');
		const owner = ownerOf();
		if (!hasFiles(event) || !owner) return;
		event.preventDefault();
		const files = [...event.dataTransfer.files];
		if (files.length) attachImages(owner, files.map(file => ({ name: file.name || 'image', blob: file })));
	});
}

function actionButton(label, handler, className = '') {
	const button = element('button', { className, text: label, attributes: { type: 'button' } });
	button.addEventListener('click', handler);
	return button;
}
async function act(comment, action, text) {
	// The form that sends this, and its text and presets as sent: the user may type on, choose other presets, or close the form and open
	// another, while the request is out.
	const form = editing?.id === comment.id ? editing : null;
	// A form sends one save at a time. The server applies saves in the order that they reach it, and of two saves sent together the
	// second, with the newer text, could reach it first.
	if (form?.saving) return;
	const sent = form?.text;
	const sentParts = [...(form?.parts ?? (action === 'edit' ? lastRequestParts(comment) : []))];
	const sentImages = [...(form?.attachments ?? (action === 'edit' ? requestImages(comment) : []))];
	const body = text === undefined ? { action } : { action, text };
	// An edit or a reply names the version of the comment that it changes; the server refuses it when another save came first.
	if (action === 'edit' || action === 'reopen') body.version = form?.version ?? comment.version;
	// An edit names the presets of the request as its form holds them, none taking them away; a reply carries those chosen for it.
	if (action === 'edit') body.parts = sentParts;
	if (action === 'reopen' && sentParts.length) body.parts = sentParts;
	// An edit of a first request names its images the same way. A form that holds images names them even when the comment no longer takes
	// any, as far as the page knows: the server says so, and the page lets them go (attachments_closed).
	if (action === 'edit' && (sentImages.length || acceptsImages(comments.find(entry => entry.id === comment.id) ?? comment))) body.attachments = sentImages.map(image => image.id);
	if (form) showSaving(form, true);
	if (action === 'delete') {
		deleting.add(comment.id);
		redrawCard(comment.id);
	}
	let saved, listVersion, making;
	try { ({ comment: saved, version: listVersion, making } = await json(`/comments/${comment.id}`, { method: 'POST', body })); }
	catch (error) {
		// Images that the server no longer keeps leave the form, which keeps the rest: the user saves again, or attaches them again.
		if (error.code === 'attachment_gone' && form) {
			const missing = new Set(error.missing ?? []);
			form.attachments = (form.attachments ?? []).filter(image => !missing.has(image.id));
			form.originalAttachments = (form.originalAttachments ?? []).filter(image => !missing.has(image.id));
			redrawImages(form);
			notice(TEXT.imagesGone(missing.size));
			return;
		}
		// The AI answered the comment, and its request takes no images any more: the form lets go of those it took, and keeps its text.
		if (error.code === 'attachments_closed' && form) {
			discardImages(newImages(form));
			form.attachments = [];
			form.originalAttachments = [];
			try { await refresh(); } catch { /* The next poll reads it. */ }
			if (editing === form) form.fresh = true;
			redrawAfterSave(comment.id, true);
			notice(TEXT.imagesClosed);
			return;
		}
		if (error.code !== 'comment_changed' && error.code !== 'comment_gone') {
			notice(TEXT.failed(error.message));
			if (deleting.delete(comment.id)) redrawCard(comment.id);
			return;
		}
		// The comment changed after the page showed it: the assistant answered it, or another tab saved, resolved or deleted it. Nothing was
		// stored. The page reads the comment as it is now, and a form keeps its text as the save that fits it now (keepDraft).
		try { await refresh(); } catch { /* The next poll reads it. */ }
		const now = error.code === 'comment_gone' ? undefined : comments.find(entry => entry.id === comment.id);
		if (form && editing === form) notice(keepDraft(form, form.comment, now));
		// A comment that was deleted already is what a delete asks for.
		else if (action !== 'delete' || now) notice(now ? TEXT.commentChangedNothing : TEXT.commentGone);
		redrawAfterSave(comment.id, Boolean(form) && (editing !== form || form.fresh));
		return;
	}
	finally { if (form) showSaving(form, false); }
	// The suggestions ticked for a reply went with it.
	if (action === 'reopen') picks.delete(comment.id);
	// The page holds the change at once, so that a form opened on the comment before the next read starts from this version of it, but only
	// while it knows of nothing newer. A read of the list that took place after the change, by a poll while the answer was on its way, holds
	// the change already, and may hold newer ones too, such as an answer of the assistant, that the comment as saved here would undo. Of two
	// changes of one comment whose answers come back in the other order, the later one stays. The next read of the list replaces them all.
	const newer = listVersion > commentsVersion && listVersion > (heldChanges.get(comment.id) ?? -1);
	if (newer) heldChanges.set(comment.id, listVersion);
	let reformed = false;
	// No form opens on a comment whose deletion is out (deleting), so a deletion leaves no form behind. Were one there, the next drawing of
	// the cards would give its text to a new comment, as for any comment that a read finds deleted (renderComments).
	if (action !== 'delete') {
		const index = newer ? comments.findIndex(entry => entry.id === saved.id) : -1;
		if (index >= 0) comments[index] = asRead(saved, making, comments[index]);
		if (form && editing === form) {
			const typedOn = form.text !== sent;
			const pickedOn = !sameParts(form.parts, sentParts);
			const attachedOn = !sameImages(form.attachments, sentImages) || uploadsOf(form).length > 0;
			if (!typedOn && !pickedOn && !attachedOn && !heldOpen(form)) editing = null;
			else {
				// Text typed on, presets changed and images attached while the form was saved stay in it, as a change to the request just
				// saved: a reply has made the comment open, so its form becomes the one that edits the request. What the user left as it was is
				// the request as saved: after a reply without words, the request asked again, with its text and presets. A form that the
				// gallery or the file picker is open on stays the same way, so that Attach and the files chosen have it to go to.
				reformed = form.mode !== 'edit';
				const request = lastRequest(saved);
				const requestParts = lastRequestParts(saved);
				const savedImages = requestImages(saved);
				Object.assign(form, {
					mode: 'edit', original: request, originalParts: [...requestParts], originalAttachments: [...savedImages], fresh: reformed, version: saved.version,
					...(reformed && !form.text?.trim() ? { text: request } : {}),
					...(pickedOn ? {} : { parts: [...requestParts] }),
					...(attachedOn ? {} : { attachments: [...savedImages] }),
				});
				if (typedOn || pickedOn || attachedOn) notice(TEXT.keptTyping);
			}
		}
	}
	try { await refresh(); } catch { /* The next poll reads the change. */ }
	redrawAfterSave(comment.id, reformed);
}
// While a form is being saved, its save button takes no clicks.
function showSaving(form, saving) {
	form.saving = saving;
	if (editing === form) $('comments').querySelector(`li.card[data-id="${CSS.escape(form.id)}"] form.inline button[type="submit"]`)?.toggleAttribute('disabled', saving);
}
// A poll that ran while a form was being saved may have read the change already without drawing the cards, so they are drawn after the
// save. While the user types in a form that stays open, which would lose its caret, only the thread of the comment is drawn again.
function redrawAfterSave(id, reformed = false) {
	if (reformed || !typingInForm()) renderComments();
	else {
		const now = comments.find(entry => entry.id === id);
		if (now) $('comments').querySelector(`li.card[data-id="${CSS.escape(id)}"] .thread`)?.replaceWith(threadOf(now));
	}
}
// Draws the card of one comment again where it is, leaving the other cards, and a form in one of them, as they are.
function redrawCard(id) {
	const now = comments.find(entry => entry.id === id);
	if (now) $('comments').querySelector(`li.card[data-id="${CSS.escape(id)}"]`)?.replaceWith(card(now));
}
// The request that an edit of a comment changes: the last text of the user.
const lastRequest = comment => [...comment.thread].reverse().find(entry => entry.author === 'user')?.text ?? '';
// The form of a comment is the one that fits its status: an edit of the request while the comment is open, and otherwise a reply, which
// opens it again.
const formMode = comment => (comment.status === 'open' ? 'edit' : 'reopen');
// The comment of a form changed after the form opened: the server refused a save of the form and stored nothing, or a read of the list found
// the comment deleted (renderComments). `now` is the comment as the page has read it since, undefined when it was deleted. The form keeps
// the text that the user typed and the presets that they chose, as the save that fits the comment now: with the version that it has now, and
// as a reply once the assistant has answered the comment or it was resolved, or as an edit once it is open again. The text and the presets
// of a deleted comment go to the composer, as a new comment on the same target, and so do the gallery and the file picker when they are
// open on the form. A form whose text and presets the user has not changed holds nothing to keep, and closes, unless the gallery or the
// file picker is open on it. Returns what the page tells the user.
function keepDraft(form, comment, now) {
	const changed = changedForm(form);
	if (!changed && !heldOpen(form)) {
		editing = null;
		return now ? TEXT.commentChangedNothing : TEXT.commentGone;
	}
	if (!now) {
		editing = null;
		// The images of the deleted comment went with it; those that the form took in go to the new comment.
		const moved = moveToComposer(comment, form.text ?? '', form.parts ?? [], newImages(form));
		handGallery(form, draft);
		const message = moved.overflow ? TEXT.commentGoneMovedOverflow(partsMax()) : TEXT.commentGoneMoved;
		return moved.dropped.length ? `${message} ${TEXT.imagesDropped(moved.dropped, imagesMax())}` : message;
	}
	const mode = formMode(now);
	// Images go with the first request only: once the AI has answered the comment, the form lets go of the images that it took in.
	const closed = !acceptsImages(now) && newImages(form).length > 0;
	if (closed) discardImages(newImages(form));
	const images = mode === 'edit' ? [...requestImages(now)] : [];
	if (!changed) {
		// The gallery or the file picker is open on a form that holds nothing of the user yet: the form starts again from the comment as it is
		// now, as a form opened on it does, and Attach gives it the presets that the gallery shows chosen (attachParts); the files chosen go
		// to it while it takes images.
		const original = mode === 'edit' ? lastRequest(now) : '';
		const parts = mode === 'edit' ? [...lastRequestParts(now)] : [];
		Object.assign(form, { mode, version: now.version, text: original, original, parts, originalParts: [...parts], attachments: images, originalAttachments: [...images], fresh: true });
		return TEXT.commentChangedNothing;
	}
	if (closed) Object.assign(form, { attachments: [], fresh: true });
	if (mode === form.mode) {
		form.version = now.version;
		// Another save may have changed the images of the request too. A save of the form names the images that the request keeps, and
		// deletes the others, so the form holds the images of the request as they are now, less those that the user took away in it, with
		// those that it took in, up to the limit: an image that the other save added stays, and one that it took away is gone. Those that the
		// form took in and that do not fit are dropped, and named. The images of the request as they are now are those that it starts from.
		let dropped = [];
		if (acceptsImages(now)) {
			const before = form.originalAttachments ?? [];
			const has = (list, image) => list.some(item => item.id === image.id);
			const added = form.attachments.filter(image => !has(before, image) && !has(images, image));
			const kept = [...images.filter(image => !has(before, image) || has(form.attachments, image)), ...added];
			dropped = kept.slice(imagesMax());
			discardImages(dropped);
			if (!sameImages(form.attachments, kept.slice(0, imagesMax()))) {
				form.attachments = kept.slice(0, imagesMax());
				redrawImages(form);
			}
		}
		form.originalAttachments = acceptsImages(now) ? images : [];
		const message = closed ? `${TEXT.commentChanged} ${TEXT.imagesClosed}` : TEXT.commentChanged;
		return dropped.length ? `${message} ${TEXT.imagesDropped(dropped.map(image => image.name), imagesMax())}` : message;
	}
	// The form is drawn again as the other kind, with the text, the presets and the caret at the end of the text. It starts from what that
	// kind starts from: the request, with its images, for an edit, and nothing for a reply. A reply holds no images, so the edit of a request
	// that a reply form turns into holds those of the request: a save of it keeps them, rather than deleting them.
	Object.assign(form, { mode, version: now.version, original: mode === 'edit' ? lastRequest(now) : '', originalParts: mode === 'edit' ? [...lastRequestParts(now)] : [],
		attachments: [...images], originalAttachments: images, fresh: true });
	const message = mode === 'edit' ? TEXT.commentReopened : TEXT.commentAnswered;
	return closed ? `${message} ${TEXT.imagesClosed}` : message;
}
// The text of a form whose comment was deleted becomes a new comment on the same slide: on the same element while the slide still has it,
// otherwise at the same point, or on the whole slide. The user checks the target and adds it, or cancels. When the slide is gone too, a
// click on a slide gives it a place. A new comment being written already keeps its own target, and this text follows its text. The presets
// of the form go with the text, up to the limit with those of the new comment; the IDs of those that do not fit are written at the end of
// the text, where the user sees them and can choose them again. The images that the form took in go with the text too, up to the limit
// with those of the new comment; those that do not fit are dropped, and named for the user, who can attach them again. Returns whether
// presets did not fit (overflow) and the names of the images that did not (dropped).
function moveToComposer(comment, text, parts, images = []) {
	const area = $('composer-text');
	const merged = [...new Set([...(draft?.parts ?? []), ...parts])];
	const fit = merged.slice(0, partsMax());
	const overflow = merged.slice(partsMax());
	const held = draft?.attachments ?? [];
	const pictures = [...held, ...images.filter(image => !held.some(item => item.id === image.id))];
	if (draft) {
		if (text.trim()) area.value = area.value.trim() ? `${area.value.trimEnd()}\n\n${text}` : text;
		draft.parts = fit;
	} else if (deckWide(comment)) {
		openDeckComposer();
		area.value = text;
		draft.parts = fit;
	} else {
		const item = comment.element_id ? elementOf(slideOf(comment.slide_id), comment.element_id, comment.element_layer) : undefined;
		// It was on the slide as it looked then, so the server has the user look at the target before it adds the comment.
		draft = { slideId: comment.slide_id, chosen: chosenNow(comment.slide_id, []), fingerprint: '', point: pointNow(comment, item), hits: [], parts: fit, attachments: [] };
		$('target').replaceChildren();
		$('composer').hidden = false;
		area.value = text;
		retarget(item, comment.point ? 'point' : 'slide');
		area.focus();
	}
	draft.attachments = pictures.slice(0, imagesMax());
	const dropped = pictures.slice(imagesMax());
	discardImages(dropped);
	if (overflow.length) area.value = listOverflow(area.value, overflow);
	renderComposerParts();
	renderComposerImages();
	return { overflow: overflow.length > 0, dropped: dropped.map(image => image.name) };
}
// Whether a form holds what no comment holds yet: text that the user typed, other than what the form started with (original), or presets
// other than those it started with (originalParts). An edit starts from the request, and a new comment and a reply from nothing, so a reply
// that the page fills in from the suggestions of the AI holds them from the start.
const changedForm = form => (Boolean(form.text?.trim()) && form.text !== (form.original ?? '')) || !sameParts(form.parts, form.originalParts)
	|| !sameImages(form.attachments, form.originalAttachments) || (form.uploading ?? uploadsOf(form).length) > 0;
// The new comment being written, as a form, with the images on their way to it.
const composerForm = () => ({ text: $('composer-text').value, parts: draft.parts, attachments: draft.attachments, originalAttachments: [], uploading: uploadsOf(draft).length });
// Cancel, Escape and a form opened on another comment ask before they throw away what the user typed or chose.
const mayDiscard = form => !changedForm(form) || confirm(TEXT.confirmDiscard);
// What the page holds that no comment holds yet: a new comment, and the change to a comment or the reply being written, each as its text,
// the IDs of its presets and the names of the images that it took in.
function unsentTexts() {
	return [draft ? composerForm() : null, editing].filter(form => form && changedForm(form))
		.map(form => [(form.text ?? '').trim(), form.parts?.length ? TEXT.partsList(form.parts) : '',
			newImages(form).length ? TEXT.imagesList(newImages(form).map(image => image.name)) : ''].filter(Boolean).join('\n'));
}
// start, for a reply, gives its presets and first words: those of the suggestions that the user ticked.
function startEditing(comment, start) {
	// The form changes the comment as the page last read it, which may be newer than its card while the cards waited for the user in another
	// form: a save of the form names that version, and the form is the kind that fits its status now. A comment deleted meanwhile has no
	// form; its card goes, and another form stays as it is.
	const now = comments.find(entry => entry.id === comment.id);
	if (!now) {
		notice(TEXT.commentGone);
		renderComments();
		return;
	}
	// A comment whose deletion is out has no form either: the text typed in it would go with it.
	if (deleting.has(now.id)) return;
	if (editing && !mayDiscard(editing)) return;
	if (editing) discardImages(newImages(editing));
	// The form keeps the comment and the version of the list that holds it: a later read without it means that it was deleted. A reply
	// filled in from the suggestions starts from nothing, as any reply does: its words and presets are not saved until it is sent.
	editing = { id: now.id, mode: formMode(now), fresh: true, version: now.version, comment: now, since: commentsVersion,
		...(start && formMode(now) === 'reopen' ? { parts: [...start.parts], originalParts: [], text: start.text, original: '' } : {}) };
	renderComments();
}
function inlineForm(comment, mode) {
	const area = element('textarea', { attributes: { rows: '3', maxlength: '4000', placeholder: mode === 'edit' ? TEXT.placeholder : TEXT.replyPlaceholder } });
	if (editing.text === undefined) editing.text = editing.original = mode === 'edit' ? lastRequest(comment) : '';
	if (editing.parts === undefined) {
		editing.parts = mode === 'edit' ? [...lastRequestParts(comment)] : [];
		editing.originalParts = [...editing.parts];
	}
	if (editing.attachments === undefined) {
		editing.attachments = mode === 'edit' ? [...requestImages(comment)] : [];
		editing.originalAttachments = [...editing.attachments];
	}
	const owner = editing;
	// The edit of a first request takes images, by the file picker, a paste, a drop, or a path written in the text.
	const images = mode === 'edit' && acceptsImages(comment) ? element('div', { className: 'image-tools' }, imageItems(owner)) : null;
	area.value = editing.text;
	area.addEventListener('input', () => {
		if (editing) editing.text = area.value;
		if (images && editing === owner) schedulePaths(owner, area);
	});
	if (images) area.addEventListener('paste', event => { if (editing === owner) pasteImages(owner, event); });
	const tools = partList === false ? null : element('div', { className: 'part-tools' }, partTools(owner, area, () => {
		if (editing !== owner) return;
		owner.fresh = true;
		redrawCard(owner.id);
	}));
	const form = element('form', { className: 'inline' }, [area, images, tools, element('div', { className: 'actions' }, [
		element('button', { className: 'primary', text: mode === 'edit' ? TEXT.save : comment.status === 'needs_user' ? TEXT.reply : comment.status === 'resolved' ? TEXT.reopenResolved : TEXT.reopen, attributes: { type: 'submit', ...(editing.saving ? { disabled: '' } : {}) } }),
		actionButton(TEXT.cancel, () => {
			if (!mayDiscard(editing)) return;
			discardImages(newImages(editing));
			editing = null;
			renderComments();
		}),
	])]);
	if (images) dropZone(form, () => (editing === owner ? owner : null));
	form.addEventListener('submit', async event => {
		event.preventDefault();
		const text = area.value.trim();
		if (mode === 'edit') {
			if (!text || owner.settling) return;
			// Paths written in the text are read, and the images on their way are waited for, before the save: they go with it, and an image that
			// did not come meanwhile stops the save once (settleImages). The card may be drawn again meanwhile, as when the user takes a part away,
			// with the text in a new box: the text read and saved is that of the form (owner.text), which the box that the user types in keeps up
			// to date, not that of this box.
			owner.settling = true;
			let missed = [];
			try { missed = await settleImages(owner, () => owner.text ?? area.value); } finally { owner.settling = false; }
			if (editing !== owner) return;
			if (missed.length) { notice(TEXT.imagesMissed(missed, false)); return; }
			const typed = (owner.text ?? area.value).trim();
			if (typed) act(comment, 'edit', typed);
			return;
		}
		// The server takes presets with a reply that says what to do with them.
		if (owner.parts.length && !text) { notice(TEXT.partsNeedText); area.focus(); return; }
		act(comment, 'reopen', text || undefined);
	});
	if (editing.fresh) {
		editing.fresh = false;
		setTimeout(() => { area.focus(); area.setSelectionRange(area.value.length, area.value.length); }, 0);
	}
	return form;
}
function threadOf(comment) {
	const last = comment.thread.length - 1;
	return element('ol', { className: 'thread' }, comment.thread.map((entry, index) => element('li', { className: `entry ${entry.author}` }, [
		element('span', { className: 'who', text: entry.author === 'user' ? TEXT.you : TEXT.assistant }),
		element('p', { text: entry.text }),
		entry.attachments?.length ? imageFigures(entry.attachments) : null,
		entry.parts?.length ? element('ul', { className: 'part-figures', attributes: { 'aria-label': TEXT.attached } }, entry.parts.map(id => partFigure(id))) : null,
		entry.suggestions?.length ? suggestionsOf(comment, entry, index === last) : null,
	])));
}
// Resolving an open request that the AI has not read leaves it undone: it is not sent, or it was sent and the AI has not read it, and a
// resolved comment is not sent. The page asks first. The finish of the review names such comments to the AI (unsent_resolved).
function mayResolve(comment) {
	if (comment.status !== 'open' || comment.seen_at) return true;
	return confirm(comment.sent_at ? TEXT.confirmResolveUnread : TEXT.confirmResolveUnsent);
}
// Resolve asks about the comment as the page last read it, which may be newer than its card: while the user is in another form, a poll
// leaves the cards as they are, and another tab may have edited the request or reopened the comment since, as a request that the AI has not
// read. A comment deleted meanwhile has nothing to resolve, and its card goes, as when a form is opened on it (startEditing); a card whose
// resolve the user called off shows the comment as it is now.
function resolveComment(comment) {
	const now = comments.find(entry => entry.id === comment.id);
	if (!now) {
		notice(TEXT.commentGone);
		renderComments();
		return;
	}
	if (mayResolve(now)) act(now, 'resolve');
	else redrawCard(now.id);
}
function card(comment) {
	const slide = slideOf(comment.slide_id);
	const item = slide && comment.element_id ? elementOf(slide, comment.element_id, comment.element_layer) : undefined;
	// A comment whose slide or element is gone has no ID for it, or one that nothing has now.
	const target = deckWide(comment) ? TEXT.targetDeck : `${comment.element_type
		? describeElement({ type: comment.element_type, label: comment.element_label, layer: comment.element_layer })
		: comment.point ? TEXT.targetPoint : TEXT.targetSlide}${!slide ? ` ${TEXT.slideGone(comment.slide_title)}` : comment.element_type && !item ? ` ${TEXT.elementGone}` : ''}`;
	const meta = [comment.seen_at ? TEXT.seen : comment.sent_at ? TEXT.sent : '', comment.status === 'addressed' && comment.addressed_revision != null ? TEXT.atRevision(comment.addressed_revision) : '',
		comment.status === 'resolved' && comment.unsent_resolved ? TEXT.resolvedUnsent : ''].filter(Boolean).join(' · ');
	// A request that is open and not sent has not reached the AI: Send to AI sends it. The mark tells it from one that was sent.
	const unsentMark = comment.status === 'open' && !comment.sent_at ? element('span', { className: 'badge unsent', text: TEXT.notSent }) : null;
	const thread = threadOf(comment);
	const actions = [];
	if (deleting.has(comment.id)) actions.push(element('span', { className: 'meta', text: TEXT.deleting }));
	else if (editing?.id !== comment.id) {
		if (comment.status === 'open') actions.push(actionButton(TEXT.edit, () => startEditing(comment)));
		if (comment.status === 'needs_user') actions.push(actionButton(TEXT.reply, () => startEditing(comment), 'primary'));
		if (comment.status !== 'resolved') actions.push(actionButton(TEXT.resolve, () => resolveComment(comment), comment.status === 'addressed' ? 'primary' : ''));
		if (comment.status === 'addressed') actions.push(actionButton(TEXT.reopen, () => startEditing(comment)));
		if (comment.status === 'resolved') actions.push(actionButton(TEXT.reopenResolved, () => startEditing(comment)));
		actions.push(actionButton(TEXT.remove, () => { if (confirm(TEXT.confirmRemove)) act(comment, 'delete'); }, 'danger'));
	}
	const node = element('li', { className: `card status-${comment.status}`, attributes: { 'data-id': comment.id } }, [
		element('div', { className: 'card-head' }, [
			element('span', { className: 'number', text: `#${comment.number}` }),
			element('span', { className: 'badge', text: TEXT.statuses[comment.status] }),
			unsentMark,
			meta ? element('span', { className: 'meta', text: meta }) : null,
		]),
		element('p', { className: 'target', text: target }),
		thread,
		editing?.id === comment.id ? inlineForm(comment, editing.mode) : element('div', { className: 'actions' }, actions),
	]);
	node.addEventListener('mouseenter', () => highlight(comment));
	node.addEventListener('mouseleave', () => { $('focus-box').hidden = true; });
	return node;
}
function renderComments() {
	cardsWait = false;
	// A form whose comment a read of the list no longer holds, though the list held it when the form opened, lost its comment: it was
	// deleted, from another tab for example. With no card left to stay in, the text goes to the form of a new comment on the same target, as
	// when a save of the form is refused for that reason; a form whose text the user has not changed closes. A form being saved leaves this to
	// the answer to its save.
	if (editing && !editing.saving && commentsVersion >= editing.since && !comments.some(entry => entry.id === editing.id)) notice(keepDraft(editing, editing.comment));
	const list = $('comments');
	list.replaceChildren();
	// The comments on the whole deck are listed with every slide.
	const listed = comment => visible(comment) && (scope === 'all' || deckWide(comment) || comment.slide_id === currentSlideId);
	// The comment being edited keeps its card whatever the slide shown and the filter, so that its form and the text in it stay in reach.
	const shown = comments.filter(comment => comment.id === editing?.id || listed(comment)).sort((left, right) => left.number - right.number);
	if (scope === 'all') {
		const groups = new Map();
		for (const comment of shown) {
			const index = slideNumber(comment.slide_id);
			// The comments on the whole deck come first, and those of removed slides last.
			const key = deckWide(comment) ? 0 : index > 0 ? index : Number.MAX_SAFE_INTEGER;
			if (!groups.has(key)) groups.set(key, []);
			groups.get(key).push(comment);
		}
		for (const key of [...groups.keys()].sort((left, right) => left - right)) {
			const first = groups.get(key)[0];
			list.append(key === 0 ? deckHeading() : groupHeading(first.slide_id, first.slide_title, groups.get(key)));
			for (const comment of groups.get(key)) list.append(card(comment));
		}
	} else {
		// One of another slide comes first, under the heading of its slide, then the comments on the whole deck under theirs, and the
		// comments of this slide follow under theirs.
		const away = shown.find(comment => !deckWide(comment) && comment.slide_id !== currentSlideId);
		const onDeck = shown.filter(deckWide);
		if (away) list.append(groupHeading(away.slide_id, away.slide_title, [away]), card(away));
		if (onDeck.length) list.append(deckHeading(), ...onDeck.map(comment => card(comment)));
		if (away || onDeck.length) list.append(groupHeading(currentSlideId));
		for (const comment of shown) if (comment !== away && !deckWide(comment)) list.append(card(comment));
	}
	// With one slide shown, the note speaks of that slide only: the comments on the whole deck, and one of another slide, may be listed above
	// it under their own headings, and they may match the filter.
	$('empty').textContent = scope === 'all' ? TEXT.noneAll : statusFilter === 'active' ? TEXT.none : TEXT.noneSlide;
	$('empty').hidden = shown.some(comment => scope === 'all' || comment.slide_id === currentSlideId);
	// The images of comments deleted or edited since go.
	pruneAttachmentUrls();
}
// The heading of the comments of a slide: a button that shows the slide. Removed slides have nowhere to go. The heading may wait with the
// cards (cardsWait), so the slide that it shows is the one that the comments under it (listed) are on by then. Without any, it is the
// heading of the slide shown.
function groupHeading(slideId, title, listed) {
	const number = slideNumber(slideId);
	const show = () => {
		const now = slideNumber(listed ? comments.find(comment => listed.some(({ id }) => id === comment.id))?.slide_id : currentSlideId);
		if (now > 0) showSlide(now - 1);
	};
	const button = actionButton(number > 0 ? TEXT.slideHeading(number, slideOf(slideId)?.title ?? title) : TEXT.removedSlide, show, 'group-heading');
	if (number <= 0) button.disabled = true;
	return element('li', { className: 'group' }, [button]);
}
// The heading of the comments on the whole deck. They belong to no slide, so it shows none.
function deckHeading() {
	return element('li', { className: 'group' }, [element('span', { className: 'group-heading', text: TEXT.deckHeading })]);
}

// What the user chose as the target of a new comment, by its names at the step of the deck that the page showed then (follow).
const chosenNow = (slideId, hits) => ({ step: layout.step, making: layout.making, slideId, hits });
// A click on a slide while a comment is being written gives that comment a new place; its text and presets stay, and so does the gallery
// that is open, or is to open once the catalog is read, on it (handGallery). The comment takes the fingerprint of the slide as the page
// shows it now: the server adds it only while the slide is still like that.
function openComposer(slide, point, hits) {
	const previous = draft;
	draft = { slideId: slide.id, chosen: chosenNow(slide.id, hits), fingerprint: slide.fingerprint, point, hits, parts: draft?.parts ?? [], attachments: draft?.attachments ?? [], triedPaths: draft?.triedPaths ?? new Set() };
	handGallery(previous, draft);
	const select = $('target');
	select.replaceChildren();
	hits.forEach((item, index) => select.append(element('option', { text: describeElement(item), attributes: { value: `element:${index}` } })));
	if (point) select.append(element('option', { text: TEXT.targetPoint, attributes: { value: 'point' } }));
	select.append(element('option', { text: TEXT.targetSlide, attributes: { value: 'slide' } }));
	$('composer').hidden = false;
	showDraftTarget();
	renderPins();
	renderComposerParts();
	renderComposerImages();
	$('composer-text').focus();
}
// A comment on the whole deck asks for a change of the deck as a whole, such as a slide to add at the end. It has no slide, so it is added
// whatever the slides show by then. A click on a slide while it is being written gives it that place instead, as for any new comment. A
// comment being written that is given the whole deck as its place keeps its text, its presets and the gallery, as in openComposer.
function openDeckComposer() {
	const previous = draft;
	draft = { slideId: null, deck: true, fingerprint: null, point: null, hits: [], parts: draft?.parts ?? [], attachments: draft?.attachments ?? [], triedPaths: draft?.triedPaths ?? new Set() };
	handGallery(previous, draft);
	$('target').replaceChildren(element('option', { text: TEXT.targetDeck, attributes: { value: 'deck' } }));
	$('composer').hidden = false;
	showDraftTarget();
	renderPins();
	renderComposerParts();
	renderComposerImages();
	$('composer-text').focus();
}
// The element that the composer targets, as one of the elements under the click.
function draftHit() {
	const value = $('target').value;
	return value.startsWith('element:') ? draft?.hits[Number(value.slice(8))] : undefined;
}
// The point of the comment being written, which goes with the element chosen for it. A hit has the frame that the user clicked on.
function draftPoint(slide) {
	const hit = draftHit();
	return pointNow({ point: draft.point, element_frame: hit }, hit ? elementOf(slide, hit.id, hit.layer) : undefined);
}
// The composer names the slide of the new comment and stays while the user looks at other slides; the target is drawn on its own slide
// only. A comment whose slide a new revision removed cannot be added until a click on a slide gives it a new place.
function showDraftTarget() {
	$('composer-text').placeholder = draft.deck ? TEXT.placeholderDeck : TEXT.placeholder;
	if (draft.deck) {
		$('composer-title').textContent = TEXT.newDeckComment;
		$('composer-add').disabled = false;
		$('focus-box').hidden = true;
		return;
	}
	const slide = slideOf(draft.slideId);
	$('composer-title').textContent = slide ? TEXT.newComment(slideNumber(draft.slideId)) : TEXT.draftSlideGone;
	$('composer-add').disabled = !slide;
	const hit = draft.slideId === currentSlideId ? draftHit() : undefined;
	const item = hit ? elementOf(slide, hit.id, hit.layer) : undefined;
	if (item) place($('focus-box'), item); else $('focus-box').hidden = true;
}
// The server did not add a comment because its slide changed after the user chose the target (`chosen`, from the choice `value`). The
// composer takes the target again from the slide as it is now, at the same place, and keeps the text. The element chosen stays chosen
// while the slide still has it; otherwise the point is, or the slide for a comment on the whole slide: another element that is now under
// the point is offered, never chosen for the user. The page shows that slide, so that the user checks the target before adding the
// comment again.
function retarget(chosen, value) {
	const slide = slideOf(draft.slideId);
	if (!slide) { showDraftTarget(); return; }
	const kept = chosen ? elementOf(slide, chosen.id, chosen.layer) : undefined;
	const point = pointNow({ point: draft.point, element_frame: chosen }, kept);
	const under = point ? elementsAt(slide, point.x, point.y, slopOf()) : [];
	openComposer(slide, point, kept ? [kept, ...under.filter(item => item !== kept)] : under);
	$('target').value = kept ? 'element:0' : value === 'slide' || !point ? 'slide' : 'point';
	showDraftTarget();
	if (slide.id !== currentSlideId) void showSlide(slideNumber(slide.id) - 1);
}
function closeComposer() {
	draft = null;
	$('composer').hidden = true;
	$('composer-text').value = '';
	$('focus-box').hidden = true;
	renderComposerParts();
	renderComposerImages();
	if (layout) renderPins();
}
function cancelComposer() {
	if (!draft || !mayDiscard(composerForm())) return;
	discardImages(draft.attachments);
	closeComposer();
}

// Whether the form of the comment being edited is on the page: it is while the comment is there, on any slide and with any filter.
const editingShown = () => Boolean(editing) && Boolean($('comments').querySelector(`li.card[data-id="${CSS.escape(editing.id)}"] form.inline`));
// Whether the user is in that form. While they are, a poll leaves the cards as they are, so that the typing, the caret and an input method's
// composition go on undisturbed. A form that the user is not in holds nothing back: it is drawn again, with its text.
const typingInForm = () => editingShown() && $('comments').querySelector('form.inline').contains(document.activeElement);

// The deck was made anew from its report, which gives its slides and elements other names, or an undo or a redo went over that. What the
// page keeps of them goes along: the slide that it shows, the target of the comment being written, and the comment that a form is open on.
// The comments come with their new names. `next` is the layout just read, and `names` tells by the ID of each step of the deck that the page
// has names of what its slides and elements are called now, or null when that is the same. Two steps can have the same content and other names.
// "" stands for what is gone: a comment being written waits for a slide then, as it does when its slide is removed. Its target is followed
// from where the user chose it (draft.chosen) and not from where it was last, so that an undo brings it back. Its fingerprint stays that of
// the slide on which the user chose the target, so that they check it before the comment is added.
function follow(next, names) {
	const find = (list, id) => (Object.hasOwn(list, id) ? list[id] : undefined);
	// from: the step that the names of the slide and of the item on it are from.
	const now = (from, slideId, item) => {
		const slides = from.making === next.making ? null : names[from.step];
		if (!slides) return { slide: slideId, item: item?.id ?? '' };
		const slide = find(slides, slideId);
		return { slide: slide?.slide_id ?? '', item: !slide || !item ? '' : item.layer === 'slide' ? find(slide.elements, item.id) ?? '' : item.id };
	};
	currentSlideId = now(layout, currentSlideId).slide;
	if (draft?.chosen) {
		const { chosen } = draft;
		draft.slideId = now(chosen, chosen.slideId).slide;
		draft.hits = chosen.hits.map(hit => ({ ...hit, id: now(chosen, chosen.slideId, hit).item }));
	}
	if (editing && !deckWide(editing.comment)) {
		const { slide_id, element_id, element_layer } = editing.comment;
		const { slide, item } = now(layout, slide_id, element_id ? { id: element_id, layer: element_layer ?? 'slide' } : null);
		editing.comment = { ...editing.comment, slide_id: slide, element_id: element_id === null ? null : item };
	}
}
// A comment as the answer to a save of the page gives it. When the deck was made anew since the page read it, the comment has names that the
// page does not know yet: until it reads them, the comment keeps those that the page has for it (`held`), if any.
function asRead(saved, making, held) {
	if (making === commentsMaking || deckWide(saved)) return saved;
	return { ...saved, slide_id: held?.slide_id ?? '', element_id: saved.element_id === null ? null : held?.element_id ?? '' };
}
// Nothing is kept until every read has succeeded: a read that fails leaves the page as it was, and the next poll tries the whole refresh
// again. When refreshes overlap, the last one started wins.
async function refresh() {
	const run = ++refreshRun;
	const next = await json(holdingQuery());
	const changed = !layout || next.hash !== layout.hash || next.making !== layout.making;
	// The page has names of the step that it shows, and of the one at which the target of a new comment was chosen. What these are called
	// now is applied once, and not kept with the slides.
	const known = new Set([layout, draft?.chosen].filter(Boolean).map(({ step }) => step));
	const { names, ...nextLayout } = changed ? await json(`/layout?${[...known].map(step => `from=${step}`).join('&')}`) : layout;
	const listed = next.comments_version !== commentsVersion ? await json('/comments') : null;
	if (run !== refreshRun) return;
	// The deck was made anew between the reads, so that the slides of one and the comments of the other do not belong together: the next poll
	// reads both again.
	if ((listed?.making ?? commentsMaking) !== nextLayout.making) return;
	failures = 0;
	$('fatal').hidden = true;
	$('main').hidden = false;
	deckState = next;
	if (listed) {
		comments = listed.comments;
		commentsVersion = listed.version;
		commentsMaking = listed.making;
		// This read started after every change that the page holds, so it holds them, or newer states of their comments.
		heldChanges.clear();
	}
	if (names) follow(nextLayout, names);
	// The form keeps the comment as read last, which tells what it is about once the comment is deleted (renderComments).
	if (editing) editing.comment = comments.find(entry => entry.id === editing.id) ?? editing.comment;
	if (changed) {
		const updated = layout && layout.hash !== nextLayout.hash;
		layout = nextLayout;
		// The images of the earlier revision are of no use now: the stage and the slide list load those of this one.
		forgetImages(layout.hash);
		const index = layout.slides.findIndex(slide => slide.id === currentSlideId);
		current = index >= 0 ? index : Math.min(current, Math.max(0, layout.slides.length - 1));
		if (updated) notice(TEXT.updated);
	}
	renderHeader();
	if (changed) {
		renderSlides();
		// The image of the slide loads on its own, and the polls go on meanwhile.
		showSlide(current, true);
		return;
	}
	if (listed) {
		updateCounts();
		renderPins();
		cardsWait = true;
	}
	if (cardsWait && !typingInForm()) renderComments();
	// An image that did not come because the deck changed meanwhile is asked for again, now that the revision of the page holds.
	if (stageState === 'stale') loadSlideImage();
	if (thumbnailsMissed && !thumbnailsLoading) loadThumbnails();
}
async function poll() {
	try {
		await refresh();
		if (partList === null && !partListLoading && Date.now() - partsAskedAt >= PARTS_RETRY_MS) preloadParts();
	} catch (error) {
		if (error.status === 404) { fatal(TEXT.closed); return; }
		if (error.status === 401) { fatal(TEXT.badToken); return; }
		failures += 1;
		if (failures >= 2) notice(TEXT.offline);
	}
	setTimeout(poll, document.hidden ? 5000 : failures ? 4000 : 1500);
}

function wire() {
	for (const node of document.querySelectorAll('[data-text]')) {
		const value = TEXT[node.dataset.text];
		if (typeof value === 'string') node.textContent = value;
	}
	document.documentElement.lang = japanese ? 'ja' : 'en';
	$('slides-nav').setAttribute('aria-label', TEXT.slides);
	$('scope-group').setAttribute('aria-label', TEXT.scopeLabel);
	$('status-filter').setAttribute('aria-label', TEXT.statusLabel);
	$('composer-text').placeholder = TEXT.placeholder;
	for (const [value, label] of Object.entries(TEXT.filters)) $('status-filter').append(element('option', { text: label, attributes: { value } }));
	$('status-filter').value = statusFilter;
	$('status-filter').addEventListener('change', () => { statusFilter = $('status-filter').value; renderPins(); renderComments(); });
	const setScope = value => {
		scope = value;
		$('scope-slide').setAttribute('aria-pressed', String(value === 'slide'));
		$('scope-all').setAttribute('aria-pressed', String(value === 'all'));
		renderComments();
	};
	$('scope-slide').addEventListener('click', () => setScope('slide'));
	$('scope-all').addEventListener('click', () => setScope('all'));
	$('previous').addEventListener('click', () => showSlide(current - 1));
	$('next').addEventListener('click', () => showSlide(current + 1));
	$('comment-slide').addEventListener('click', () => { if (layout) openComposer(layout.slides[current], null, []); });
	$('comment-deck').addEventListener('click', () => { if (layout) openDeckComposer(); });
	const stage = $('stage');
	stage.addEventListener('mousemove', event => {
		if (!targetable()) { $('hover-box').hidden = true; return; }
		const point = pointOf(event);
		const [item] = elementsAt(layout.slides[current], point.x, point.y, slopOf());
		if (item) place($('hover-box'), item); else $('hover-box').hidden = true;
	});
	stage.addEventListener('mouseleave', () => { $('hover-box').hidden = true; });
	stage.addEventListener('click', event => {
		if (!targetable()) return;
		const point = pointOf(event);
		openComposer(layout.slides[current], point, elementsAt(layout.slides[current], point.x, point.y, slopOf()));
	});
	$('stage-retry').addEventListener('click', event => {
		event.stopPropagation();
		if (!layout) return;
		loadSlideImage();
		loadThumbnails();
	});
	$('target').addEventListener('change', showDraftTarget);
	$('composer-cancel').addEventListener('click', cancelComposer);
	// Images: the file picker attaches to the form that opened it, or to the form that took its place meanwhile; the composer takes a paste
	// into its text, a drop, and paths written in its text. A picture of a request shows large in the viewer. Dismissed, the picker holds no
	// form any more.
	$('image-picker').addEventListener('change', () => {
		const files = [...$('image-picker').files];
		const owner = pickerOwner;
		pickerOwner = null;
		if (files.length && owner) attachImages(owner, files.map(file => ({ name: file.name, blob: file })));
	});
	$('image-picker').addEventListener('cancel', () => { pickerOwner = null; });
	$('composer-text').addEventListener('input', () => { if (draft) schedulePaths(draft, $('composer-text')); });
	$('composer-text').addEventListener('paste', event => { if (draft) pasteImages(draft, event); });
	dropZone($('composer'), () => draft);
	document.addEventListener('dragover', event => {
		if (!hasFiles(event) || event.defaultPrevented) return;
		event.preventDefault();
		event.dataTransfer.dropEffect = 'none';
	});
	document.addEventListener('drop', event => { if (hasFiles(event)) event.preventDefault(); });
	$('viewer-close').addEventListener('click', () => $('viewer').close());
	$('viewer').addEventListener('click', event => { if (event.target === $('viewer')) $('viewer').close(); });
	// Closed, the viewer holds its image no more. A close event that comes after the viewer opened again on another image leaves it.
	$('viewer').addEventListener('close', () => {
		if ($('viewer').open) return;
		delete $('viewer-image').dataset.attachment;
		$('viewer-image').removeAttribute('src');
		pruneAttachmentUrls();
	});
	$('gallery-search').placeholder = TEXT.gallerySearch;
	$('gallery-search').setAttribute('aria-label', TEXT.gallerySearch);
	$('gallery-search').addEventListener('input', () => {
		if (!gallery) return;
		gallery.query = $('gallery-search').value;
		renderGalleryMain();
	});
	$('gallery-apply').addEventListener('click', () => {
		const shown = closeGallery();
		if (shown) attachParts(shown);
	});
	$('gallery-cancel').addEventListener('click', closeGallery);
	// Escape closes the gallery at once too, through the cancel event of the dialog. The close event covers a closing without one; a close event
	// that comes after the gallery opened again leaves it open.
	$('gallery').addEventListener('cancel', closeGallery);
	$('gallery').addEventListener('close', () => {
		if (!$('gallery').open) closeGallery();
	});
	$('composer').addEventListener('submit', async event => {
		event.preventDefault();
		if (!draft || (!draft.deck && !slideOf(draft.slideId)) || draft.sending) return;
		// What is sent: the user may type on, pick another target or click another place while the request is out. Paths of images written in
		// the text are read first, and the images on their way are waited for: they go with the comment, and an image that did not come
		// meanwhile stops it once (settleImages). A composer given another place or closed meanwhile is added again from there.
		const sent = draft;
		sent.sending = true;
		const missed = await settleImages(sent, () => $('composer-text').value).catch(() => []);
		if (draft !== sent) { sent.sending = false; return; }
		if (missed.length) {
			sent.sending = false;
			notice(TEXT.imagesMissed(missed, true));
			return;
		}
		const value = $('target').value;
		const body = draft.deck ? { target: 'deck', text: $('composer-text').value } : { slide_id: draft.slideId, slide_fingerprint: draft.fingerprint, text: $('composer-text').value };
		const hit = draftHit();
		if (hit) Object.assign(body, { element_id: hit.id, element_layer: hit.layer });
		if (!draft.deck && value !== 'slide' && draft.point) body.point = draft.point;
		const sentParts = [...draft.parts];
		if (sentParts.length) body.parts = sentParts;
		const sentImages = [...draft.attachments];
		if (sentImages.length) body.attachments = sentImages.map(image => image.id);
		let added, listVersion, making;
		try { ({ comment: added, version: listVersion, making } = await json('/comments', { method: 'POST', body })); }
		catch (error) {
			// Images that the server no longer keeps leave the composer, which keeps the rest: the user adds the comment again.
			if (error.code === 'attachment_gone') {
				const missing = new Set(error.missing ?? []);
				const form = holderOf(sent);
				if (form) {
					form.attachments = form.attachments.filter(image => !missing.has(image.id));
					redrawImages(form);
				}
				notice(TEXT.imagesGone(missing.size));
				return;
			}
			if (error.code !== 'slide_changed') { notice(TEXT.failed(error.message)); return; }
			// The slide changed after the target was chosen. The page reads the slide as it is now; until it has, another try is refused the
			// same way. A comment that the user gave another place meanwhile keeps it.
			try { await refresh(); } catch { /* The next poll reads it. */ }
			if (draft === sent) retarget(draftHit(), $('target').value);
			handGallery(sent, draft);
			notice(draft?.chosen && !slideOf(draft.slideId) ? TEXT.draftSlideGone : TEXT.slideChanged);
			return;
		}
		finally { sent.sending = false; }
		// The composer closes only on the comment that it sent; one that has another target or place now stays, text and all.
		const same = draft === sent && $('target').value === value;
		const typed = same ? $('composer-text').value : '';
		const typedOn = typed !== body.text && typed.trim() !== '';
		const pickedOn = same && !sameParts(draft.parts, sentParts);
		const attachedOn = same && (!sameImages(draft.attachments, sentImages) || uploadsOf(draft).length > 0);
		// A composer that the gallery or the file picker is open on stays the same way, as the edit of the comment just added, so that Attach
		// and the files chosen have a form to go to.
		const choosing = heldOpen(sent);
		if (same && !typedOn && !pickedOn && !attachedOn && !choosing) {
			closeComposer();
			notice(TEXT.added);
		} else if (same && !editing) {
			// Text typed on, presets changed and images attached while the comment was added stay, as a change to it, as they do when a reply
			// is saved. What the user left as it was is the comment as added.
			const request = lastRequest(added);
			const requestParts = lastRequestParts(added);
			const addedImages = requestImages(added);
			editing = {
				id: added.id, mode: 'edit', fresh: true, text: typedOn ? typed : request, original: request,
				parts: pickedOn ? [...draft.parts] : [...requestParts], originalParts: [...requestParts],
				attachments: attachedOn ? [...draft.attachments] : [...addedImages], originalAttachments: [...addedImages], triedPaths: draft.triedPaths,
				version: added.version, comment: asRead(added, making, { slide_id: draft.slideId, element_id: draftHit()?.id ?? '' }), since: listVersion,
			};
			closeComposer();
			handGallery(sent, editing);
			notice(typedOn || pickedOn || attachedOn ? TEXT.keptTyping : TEXT.added);
		} else {
			// The images that went with the comment are its own now; a composer that stays open keeps the others.
			if (draft) {
				draft.attachments = draft.attachments.filter(image => !sentImages.some(item => item.id === image.id));
				renderComposerImages();
			}
			notice(TEXT.added);
		}
		try { await refresh(); } catch { /* The next poll reads the change. */ }
		// A poll that ran meanwhile may have drawn the new comment already, without the form that now holds the text.
		if (!typingInForm()) renderComments();
	});
	$('send').addEventListener('click', async () => {
		try {
			const result = await json('/submit', { method: 'POST', body: {} });
			notice(result.delivered ? TEXT.sentWaiting : TEXT.sentIdle);
			await refresh();
		} catch (error) { notice(TEXT.failed(error.message)); }
	});
	// Finish review tells the assistant that the user wants no more changes. Text typed and presets chosen on the page that no comment holds
	// yet, and questions of the AI that have no answer, are the user's to leave: the page asks first.
	$('finish').textContent = TEXT.finish;
	$('finish').title = TEXT.finishHelp;
	$('finish').addEventListener('click', async () => {
		if (finishing || !targetable()) return;
		if (unsentTexts().length && !confirm(TEXT.confirmFinishTyping)) return;
		const questions = comments.filter(comment => comment.status === 'needs_user').length;
		if (questions && !confirm(TEXT.confirmFinishQuestions(questions))) return;
		finishing = true;
		renderHeader();
		// The user finishes the revision whose slides the page shows. An edit and its undo make a new revision of the same content, which a
		// poll finds without loading the slides again: when the last poll found the content of the slides, its revision is the one shown. The
		// server refuses the finish once the deck has changed since, by an edit that the page has not loaded yet; the page then loads the new
		// revision, and the user looks at it before finishing again.
		const { revision, hash } = deckState.hash === layout.hash ? deckState : layout;
		let message;
		try {
			const result = await json('/finish', { method: 'POST', body: { revision, hash } });
			message = result.delivered ? TEXT.finishedWaiting : TEXT.finishedIdle;
		} catch (error) {
			message = error.code === 'open_comments' ? TEXT.finishOpen : error.code === 'deck_changed' ? TEXT.finishChanged : TEXT.failed(error.message);
		} finally { finishing = false; }
		try { await refresh(); } catch { renderHeader(); }
		// After the refresh, so that the notice of a new revision does not take the place of this one.
		notice(message);
	});
	document.addEventListener('keydown', event => {
		// A key that an input method takes, such as Escape that cancels a conversion, is not for the page.
		if (event.isComposing || event.keyCode === 229) return;
		// The gallery and the viewer take their own keys: Escape closes them and nothing else.
		if ($('gallery').open || $('viewer').open) return;
		if (event.target instanceof HTMLElement && event.target.closest('input, textarea, select')) {
			if (event.key === 'Escape' && event.target.id === 'composer-text') cancelComposer();
			return;
		}
		if (event.key === 'Escape') cancelComposer();
		else if (event.key === 'ArrowLeft' || event.key === 'PageUp') showSlide(current - 1);
		else if (event.key === 'ArrowRight' || event.key === 'PageDown') showSlide(current + 1);
	});
	// Closing or reloading the tab with typed text or chosen presets that no comment holds yet asks first.
	window.addEventListener('beforeunload', event => {
		if (!unsentTexts().length) return;
		event.preventDefault();
		event.returnValue = '';
	});
}

wire();
if (!token) fatal(TEXT.noToken); else poll();
