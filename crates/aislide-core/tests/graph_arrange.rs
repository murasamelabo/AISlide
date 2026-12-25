//! Diagrams whose author names boxes and arrows and no coordinates. What is measured is the drawing, in pixels of the slide.
use aislide_core::{editing::{create_with_setup, PresentationSetup}, execute_request};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{json, Value};
use std::collections::BTreeMap;

type Rect = [f64; 4];
type Point = [f64; 2];

/// A diagram in short. `|` parts the entries: `id label` for a node, with `?` (decision), `=` (store) or `~` (rounded) before the ID and `@group`
/// behind it; `from>to label` for an edge, which is called e0, e1 and so on; `id label` for a group, with `@parent` behind the ID.
fn diagram(nodes: &str, edges: &str, groups: &str) -> Value {
    let entries = |text: &str| -> Vec<(String, Option<String>, String)> {
        text.split('|').map(str::trim).filter(|entry| !entry.is_empty()).map(|entry| {
            let (name, label) = entry.split_once(' ').unwrap_or((entry, ""));
            let (id, home) = name.split_once('@').map_or((name, None), |(id, home)| (id, Some(home.to_owned())));
            (id.to_owned(), home, label.trim().to_owned())
        }).collect()
    };
    let nodes: Vec<Value> = entries(nodes).into_iter().map(|(id, group, label)| {
        let kind = match id.as_bytes()[0] { b'?' => "diamond", b'=' => "cylinder", b'~' => "rounded_rectangle", _ => "rectangle" };
        let mut node = json!({"id":id.trim_start_matches(['?', '=', '~']),"label":label,"kind":kind});
        if let Some(group) = group { node["group"] = json!(group); }
        node
    }).collect();
    let edges: Vec<Value> = entries(edges).into_iter().enumerate().map(|(index, (ends, _, label))| {
        let (source, target) = ends.split_once('>').unwrap();
        json!({"id":format!("e{index}"),"source":source,"target":target,"label":label})
    }).collect();
    let groups: Vec<Value> = entries(groups).into_iter().map(|(id, parent, label)| {
        let mut group = json!({"id":id,"label":label});
        if let Some(parent) = parent { group["parent"] = json!(parent); }
        group
    }).collect();
    let mut input = json!({"version":1,"title":"","nodes":nodes,"edges":edges});
    if !groups.is_empty() { input["groups"] = json!(groups); }
    input
}

/// The same diagram with a picture on every node, in a card or as an icon with its name below.
fn pictured(mut input: Value, icons: bool) -> Value {
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><circle cx="48" cy="48" r="40" fill="#1f4e79"/></svg>"##;
    let icon = execute_request(json!({"op":"create_graph_icon","base64":STANDARD.encode(drawing),"mime_type":"image/svg+xml","alt":"Synthetic icon"})).unwrap();
    for node in input["nodes"].as_array_mut().unwrap() {
        node["icon"] = icon.clone();
        if icons { node["presentation"] = json!("icon"); }
    }
    input
}

fn detailed(mut input: Value, details: &[&str]) -> Value {
    for (node, detail) in input["nodes"].as_array_mut().unwrap().iter_mut().zip(details) { node["detail"] = json!(detail); }
    input
}

/// As much as a diagram may have: 48 boxes in 16 groups and 64 arrows.
fn largest() -> Value {
    let words = ["Portal", "Mobile", "Partner", "Kiosk", "Batch", "Feeds", "Sign-in", "Limits", "Routing", "Cache", "Queue", "Checks", "Orders", "Pricing", "Carts", "Stock", "Returns", "Offers", "Billing", "Refunds", "Taxes", "Picking", "Packing", "Labels", "Ledger", "Audit", "Reports", "Carrier", "Customs", "Tracking", "Archive", "Search", "Metrics", "Alerts", "Mail", "Survey", "Lake", "Models", "Forecast", "Planning", "Supply", "Vendors", "Boards", "Exports", "Budget", "Hiring", "Fleet", "Energy"];
    let nodes: Vec<Value> = words.iter().enumerate().map(|(at, label)| json!({"id":format!("n{at}"),"label":label,"group":format!("g{}", at / 3)})).collect();
    let aslant = (0..22).map(|at| { let from = (at * 41 + 10) / 21; (from, if from % 6 == 5 { from + 5 } else { from + 7 }) });
    let edges: Vec<Value> = (0..42).map(|at| (at, at + 6)).chain(aslant).enumerate().map(|(at, (from, to))| json!({"id":format!("e{at}"),"source":format!("n{from}"),"target":format!("n{to}")})).collect();
    let groups: Vec<Value> = ["Channels", "Inputs", "Edge", "Control", "Sales", "Goods", "Money", "Depot", "Books", "Freight", "Records", "Contact", "Insight", "Demand", "Steering", "Assets"].iter().enumerate().map(|(at, label)| json!({"id":format!("g{at}"),"label":label})).collect();
    json!({"version":1,"title":"","nodes":nodes,"edges":edges,"groups":groups})
}

/// Two groups that are the same thing twice, with a copy from the last box of the one to that of the other.
fn regions() -> Value {
    diagram("~o Head office | er ExpressRoute | h1@east Hub firewall | a1@east Order app | =d1@east Orders | h2@west Hub firewall | a2@west Order app | =d2@west Orders",
        "o>er | er>h1 | er>h2 standby | h1>a1 | a1>d1 | h2>a2 | a2>d2 | d1>d2 replication", "east Japan East | west Japan West")
}

/// Groups that say who does a step, between whom the work goes back and forth.
fn work() -> Value {
    diagram("a@customer 依頼する | b@sales 見積もる | c@customer 確認する | d@plant 製作する | e@plant 検査する | f@sales 納品する | g@customer 受け取る",
        "a>b | b>c | c>d 発注 | d>e | e>f | f>g | e>d 不良", "customer 顧客 | sales 営業 | plant 工場")
}

/// A long flow from which an early decision leads to the end.
fn incident() -> Value {
    diagram("~a Alert fires | t On-call engineer triages | ?s Customer impact? | w Fix in working hours | i Open an incident | c Update the status page | m Mitigate | ?v Service restored? | r Write the review | ~p Close",
        "a>t | t>s | s>w No | s>i Yes | i>c | i>m | m>v | v>m No | v>r Yes | c>r | r>p | w>p", "")
}

/// Two decisions, each of which leads on and back to a step before it.
fn shipping() -> Value {
    diagram("~i Idea | s Spec | v Design review | ?ok Approved? | b Build | c Code review | ?t Tests green? | ~r Release | m Measure",
        "i>s | s>v | v>ok | ok>b Yes | ok>s No | b>c | c>t | t>r Yes | t>b No | r>m", "")
}

/// A decision after which the way that goes on farthest is not the one that the input names first.
fn alarm() -> Value {
    diagram("~m 監視が検知する | a 当番が一次対応する | ?q 30分で直ったか | r 記録を残す | l リーダーに連絡する | b 利用部門に知らせる | f 開発が原因を直す | ~z 振り返りを行う",
        "m>a | a>q | q>r はい | q>l いいえ | l>b | l>f | f>z | b>z | r>z", "")
}

/// Three questions in a row, with something to do first where the answer is no.
fn questions() -> Value {
    diagram("~s 開始 | ?a 18歳以上か | ?b 同意しているか | ?c 住所があるか | d 登録する | e 保護者に確認する | f 同意をお願いする | g 住所を入力してもらう | ~z 完了",
        "s>a | a>b はい | a>e いいえ | b>c はい | b>f いいえ | c>d はい | c>g いいえ | d>z | e>b | f>c | g>d", "")
}

/// Two arrows with labels between the first box and the one beside it, where the frame ends right next to them.
fn payment() -> Value {
    diagram("s Shop | b Bank | c Card network | i Card issuer | ~u Buyer",
        "u>s card data | s>b request | b>c request | c>i request | i>c approval | c>b approval | b>s approval | s>u receipt", "")
}

/// A check that leads back into the group from which its data comes, to a store that others read.
fn platform() -> Value {
    diagram("erp@src 基幹システム | crm@src 顧客管理 | iot@src 工場センサー | rt@in ストリーム処理 | bt@in 夜間バッチ | =raw@lake 生データ | =cur@lake 整形済みデータ | dq 品質チェック | bi@use ダッシュボード | ml@use 需要予測モデル | ap@use 社内アプリ",
        "erp>bt | crm>bt | iot>rt | rt>raw | bt>raw | raw>dq | dq>cur | cur>bi | cur>ml | cur>ap", "src データソース | in 取り込み | lake データレイク | use 活用")
}

/// Two zones that write to one database, and the copy of it in the second one.
fn zones() -> Value {
    diagram("~c Clients | lb Load balancer | a1@za Web server A | b1@za App server A | =d1@za Primary database | a2@zb Web server B | b2@zb App server B | =d2@zb Standby database",
        "c>lb | lb>a1 | lb>a2 | a1>b1 | a2>b2 | b1>d1 | b2>d1 | d1>d2 replication", "za Availability zone A | zb Availability zone B")
}

/// One question after the other, each with an answer that ends the matter.
fn exits() -> Value {
    diagram("~s 対象システム | ?o OSのサポート期限が近いか | ?c 改修できるか | ?r 利用者は多いか | rh そのまま移す | rp 作り直す | sa SaaSに置き換える | kp 現状のまま使う",
        "s>o | o>c はい | o>kp いいえ | c>r はい | c>sa いいえ | r>rp はい | r>rh いいえ", "")
}

struct Sample {
    name: &'static str,
    input: Value,
    /// Pairs of arrows that cross each other at most.
    crossings: usize,
    /// The narrowest frame that takes the diagram: 0 a half of the slide, 1 two thirds, 2 the full width.
    narrowest: usize,
    /// The boxes whose text may be divided inside a word in a narrower frame than the full width, which is reported.
    divided: &'static [&'static str],
}

fn samples() -> Vec<Sample> {
    let sample = |name, input, crossings, narrowest| Sample { name, input, crossings, narrowest, divided: &[] };
    let mut samples = vec![
        sample("a chain of three", diagram("a 申請を受け付ける | b 内容を確認する | c 支払いを行う", "a>b | b>c", ""), 0, 0),
        sample("a chain of five", diagram("a Collect requests | b Set priorities | c Build and test | d Review with users | e Release", "a>b | b>c | c>d | d>e", ""), 0, 0),
        sample("a chain of eight", diagram("a 問い合わせを受け付ける | b 内容を分類する | c 担当者を決める | d 原因を調べる | e 回答案を作る | f 上長が確認する | g お客様に回答する | h 改善点を記録する", "a>b | b>c | c>d | d>e | e>f | f>g | g>h", ""), 0, 0),
        sample("a hub", diagram("tokyo 東京店 | osaka 大阪店 | nagoya 名古屋店 | ~auth 社員サインイン | service 在庫集約サービス | page 在庫確認画面", "tokyo>service | osaka>service | nagoya>service | auth>service | service>page", ""), 0, 0),
        sample("an approval with a way back", diagram("request 申請書を作成する | check 経理が確認する | ?ok 不備はあるか | approve 部長が承認する | pay 支払いを行う | fix 申請者が修正する",
            "request>check | check>ok | ok>approve いいえ | approve>pay | ok>fix はい | fix>check 再提出", ""), 0, 0),
        sample("a decision tree", diagram("?q1 Is the data structured? | ?q2 Many writes per second? | ?q3 Read often? | a Distributed database | b Relational database | c Hot object storage | d Archive storage",
            "q1>q2 Yes | q1>q3 No | q2>a Yes | q2>b No | q3>c Yes | q3>d No", ""), 0, 0),
        sample("a tree of nine", diagram("r 問い合わせ | a 製品の使い方 | b 料金と契約 | c 障害の報告 | a1 ヘルプを案内する | a2 サポートが回答する | b1 営業に引き継ぐ | c1 障害情報を確認する | c2 開発に連絡する",
            "r>a | r>b | r>c | a>a1 | a>a2 | b>b1 | c>c1 | c>c2", ""), 0, 0),
        sample("three tiers", diagram("lb@web ロードバランサー | w1@web Webサーバー1 | app1@app 注文サービス | app2@app 会員サービス | app3@app 在庫サービス | =db@data 業務データベース | cache@data キャッシュ",
            "lb>app1 | w1>app2 | w1>app3 | app1>db | app2>db | app3>db | app2>cache", "web 公開層 | app アプリケーション層 | data データ層"), 1, 0),
        sample("a network in a network", diagram("~user Users | gateway@front Application gateway | web@back Web app | jobs@back Batch jobs | =store Database",
            "user>gateway HTTPS | gateway>web | gateway>jobs | web>store | jobs>store", "net Virtual network | front@net Front subnet | back@net Private subnet"), 0, 0),
        sample("one to five to three", diagram("order 注文データ | p1 在庫の引き当て | p2 出荷の指示 | p3 請求書の発行 | p4 売上の計上 | p5 ポイントの付与 | d1 物流部 | d2 経理部 | d3 販売促進部",
            "order>p1 | order>p2 | order>p3 | order>p4 | order>p5 | p1>d1 | p2>d1 | p3>d2 | p4>d2 | p5>d3", ""), 0, 0),
        // The name of the first database ends its line before the short word, not before the particle.
        sample("a move to other machines", diagram("a@old 現在のサーバー | =b@old 現在のDB | m 移行ツール | c@new 新しいサーバー | =d@new 新しいDB", "a>m | b>m | m>c | m>d | c>d", "old オンプレミス | new クラウド"), 0, 0),
        sample("branches that join again", diagram("push Push a branch | test Run the tests | scan Scan for secrets | review Review | merge Merge | deploy Deploy", "push>test | push>scan | test>review | scan>review | review>merge | merge>deploy", ""), 0, 0),
        sample("states with ways back", diagram("~new 受付済み | ~paid 入金済み | ~sent 出荷済み | ~done 完了 | ~cancel キャンセル", "new>paid 入金 | paid>sent 出荷 | sent>done 受領 | new>cancel 取消 | paid>cancel 返金 | sent>paid 返品", ""), 0, 0),
        sample("two processes side by side", diagram("a Collect logs | b Find anomalies | c Alert the team | x Take a backup | y Test the restore", "a>b | b>c | x>y", ""), 0, 0),
        sample("a label on every arrow", diagram("page 画面 | api APIサーバー | queue メッセージキュー | worker ワーカー | =db データベース", "page>api HTTPSで送信 | api>queue 依頼を登録 | queue>worker 順に取り出す | worker>db 結果を保存 | api>db 状態を照会", ""), 0, 0),
        sample("boxes with a detail", detailed(diagram("a Kick-off | b Pilot | c Review | d Rollout", "a>b | b>c | c>d", ""), &["Agree on goals, roles and the date of the first release.", "Two teams use the new process with real requests.", "Compare lead time and errors with last quarter.", "All teams switch; the old form is closed."]), 0, 0),
        sample("icons", pictured(diagram("u 利用者 | p スマートフォン | k 認証 | c クラウド | d 顧客データ", "u>p | p>k | p>c | c>d", ""), true), 0, 0),
        sample("cards with a picture", pictured(diagram("s Shop floor | m Mobile app | k Sign-in | c Stock service | d Stock data", "s>c | m>k | k>c | c>d", ""), false), 0, 0),
        sample("phases that need more than one row", diagram("a@plan 要件を整理する | b@plan 方針を決める | c@plan 費用を見積もる | d@make 設計する | e@make 実装する | f@make 試験する | g@run 公開する | h@run 監視する | i@run 改善する", "a>b | b>c | c>d | d>e | e>f | f>g | g>h | h>i", "plan 企画 | make 開発 | run 運用"), 0, 0),
        sample("sixteen services", diagram("a Web | b モバイル | c 管理画面 | d 認証 | e API | f 注文 | g 在庫 | h 決済 | i 配送 | j 通知 | k 検索 | l 分析 | =m 注文DB | =n 在庫DB | o 決済代行 | p メール",
            "a>d | b>d | c>d | a>e | b>e | c>e | e>f | e>g | e>h | e>k | f>i | f>j | f>m | g>n | h>o | i>j | h>j | k>n | f>l | h>l | j>p | d>e | g>l | i>n", ""), 6, 0),
        sample("sites and networks", diagram("pc@site 社内PC | router@site 拠点ルーター | vpn@hub VPNゲートウェイ | fw@hub ファイアウォール | web@appnet 業務アプリ | =sql@datanet 業務DB | log ログ保管", "pc>router | router>vpn 専用線 | vpn>fw | fw>web | web>sql | fw>log",
            "site 本社拠点 | cloud クラウド環境 | hub@cloud 共通ネットワーク | appnet@cloud アプリ | datanet@cloud データ"), 0, 0),
        sample("services beside a network", diagram("~user Users | door Front Door | app@web App Service | =db@data SQL Database | key Key Vault | mon Azure Monitor | id Microsoft Entra ID", "user>door HTTPS | door>app | app>db | app>key | app>mon | app>id",
            "net Virtual network | web@net App subnet | data@net Data subnet"), 0, 0),
        sample("tiers with their duties", detailed(diagram("web@front Web | api@back API | bus@back Bus | =db@store Data", "web>api REST | api>db SQL | api>bus events", "front Front end | back Services | store Storage"),
            &["Renders the pages and checks the sign-in.", "Holds the rules of the business.", "Passes events to other teams.", "Keeps orders for ten years."]), 0, 0),
        sample("an agent and its tools", diagram("~u User | ui Chat page | plan@a Planner | tool@a Tool caller | =mem@a Memory | llm Language model | crm CRM | mail Mail",
            "u>ui asks | ui>plan | plan>tool | plan>mem | plan>llm prompt | tool>crm | tool>mail", "a Agent"), 0, 0),
        sample("one desk and ten departments", diagram("desk 総合窓口 | a 総務部 | b 人事部 | c 経理部 | d 法務部 | e 営業部 | f 開発部 | g 品質保証部 | h 情報システム部 | i 広報部 | j 監査室",
            "desk>a | desk>b | desk>c | desk>d | desk>e | desk>f | desk>g | desk>h | desk>i | desk>j", ""), 0, 0),
        sample("a gateway to nine services", diagram("~user Browser | gate API gateway | a@all Sales operations | b@all Customer support | c@all Finance and tax | d@all Legal affairs | e@all Human resources | f@all Product design | g@all Data platform | h@all Site reliability | i@all Procurement",
            "user>gate HTTPS | gate>a | gate>b | gate>c | gate>d | gate>e | gate>f | gate>g | gate>h | gate>i", "all Services"), 0, 0),
        sample("two regions and a copy", regions(), 0, 0),
        // In a narrow frame the groups are blocks, and two of the arrows between them cross.
        sample("who does what", work(), 1, 0),
        sample("an incident with a short way out", incident(), 0, 0),
        sample("an application with three ways out", diagram("~a 応募を受け付ける | b 書類を確認する | ?c 通過か | d 一次面接 | ?e 合格か | f 最終面接 | ?g 採用するか | h 条件を提示する | ~i 入社手続き | ~x お見送りの連絡",
            "a>b | b>c | c>d はい | c>x いいえ | d>e | e>f はい | e>x いいえ | f>g | g>h はい | g>x いいえ | h>i", ""), 0, 0),
        sample("a feature on its way to release", shipping(), 0, 0),
        sample("an alarm and who hears of it", alarm(), 0, 0),
        sample("questions with a step for each no", questions(), 0, 0),
        sample("a payment and its answers", payment(), 0, 0),
        sample("a data platform", platform(), 0, 0),
        sample("two zones and a standby", zones(), 0, 0),
        sample("questions that end the matter", exits(), 0, 0),
        sample("the largest diagram", largest(), 0, 2),
    ];
    // Seven boxes in a row leave each of them 42 pixels in a half of the slide. Undivided, these words would be too small to read.
    samples.iter_mut().find(|sample| sample.name == "sixteen services").unwrap().divided = &["b", "p"];
    // Four groups beside each other leave each box 60 pixels there, so words are divided at every size of text from 12 pixels on.
    samples.iter_mut().find(|sample| sample.name == "a data platform").unwrap().divided = &["ap"];
    samples
}

fn rect(element: &Value) -> Rect { ["x", "y", "width", "height"].map(|key| element[key].as_f64().unwrap()) }

/// Whether two rectangles come closer than `space`; with a negative one, whether they overlap by more than that.
fn meet(one: Rect, other: Rect, space: f64) -> bool {
    one[0] < other[0] + other[2] + space && other[0] < one[0] + one[2] + space && one[1] < other[1] + other[3] + space && other[1] < one[1] + one[3] + space
}

fn holds(outer: Rect, inner: Rect) -> bool {
    inner[0] >= outer[0] - 0.6 && inner[1] >= outer[1] - 0.6 && inner[0] + inner[2] <= outer[0] + outer[2] + 0.6 && inner[1] + inner[3] <= outer[1] + outer[3] + 0.6
}

/// A piece of a line of 1.2 pixels.
fn piece(pair: &[Point]) -> Rect {
    [pair[0][0].min(pair[1][0]) - 0.6, pair[0][1].min(pair[1][1]) - 0.6, (pair[0][0] - pair[1][0]).abs() + 1.2, (pair[0][1] - pair[1][1]).abs() + 1.2]
}

/// What stands on the slide, by the IDs of the diagram.
#[derive(Debug, Default, PartialEq)]
struct Drawing {
    frame: Rect,
    boxes: BTreeMap<String, Rect>,
    groups: BTreeMap<String, Rect>,
    labels: BTreeMap<String, Rect>,
    lines: BTreeMap<String, Vec<Point>>,
    sizes: BTreeMap<String, f64>,
}

impl Drawing {
    fn of(element: &Value) -> Self {
        let mut drawing = Self { frame: rect(element), ..Default::default() };
        drawing.read(element, rect(element));
        drawing
    }

    fn read(&mut self, group: &Value, place: Rect) {
        let scale = [place[2] / group["view_width"].as_f64().unwrap(), place[3] / group["view_height"].as_f64().unwrap()];
        for child in group["children"].as_array().unwrap() {
            let own = rect(child);
            let there = [place[0] + own[0] * scale[0], place[1] + own[1] * scale[1], own[2] * scale[0], own[3] * scale[1]];
            let (rest, name) = child["id"].as_str().unwrap().rsplit_once('-').unwrap();
            let name = name.to_owned();
            let size = child["font_size"].as_f64().map(|size| size * scale[1]);
            match rest.rsplit_once('-').unwrap().1 {
                "n" => {
                    self.boxes.insert(name.clone(), there);
                    if child["text"].as_str().is_some_and(|text| !text.is_empty()) { self.sizes.insert(name, size.unwrap()); }
                }
                "nt" => { self.sizes.insert(name, size.unwrap()); }
                "g" => { self.groups.insert(name, there); }
                "et" => { self.labels.insert(name, there); }
                "e" => {
                    let points = child["routing"]["points"].as_array().unwrap().iter().map(|point| [there[0] + point[0].as_f64().unwrap() * there[2], there[1] + point[1].as_f64().unwrap() * there[3]]).collect();
                    self.lines.insert(name, points);
                }
                _ => {}
            }
            if child["children"].is_array() { self.read(child, there); }
        }
    }

    /// What nobody would let pass who looks at the slide.
    fn faults(&self, input: &Value) -> Vec<String> {
        let mut faults = Vec::new();
        let boxes: Vec<_> = self.boxes.iter().collect();
        for (at, (one, block)) in boxes.iter().enumerate() {
            if !holds(self.frame, **block) { faults.push(format!("{one} leaves the frame")); }
            for (other, behind) in &boxes[..at] { if meet(**block, **behind, 2.0) { faults.push(format!("{one} lies on {other}")); } }
        }
        let list = |field: &str| input[field].as_array().cloned().unwrap_or_default();
        let around = |start: &Value| {
            let (mut found, mut next) = (Vec::new(), start.as_str().map(str::to_owned));
            while let Some(id) = next {
                next = list("groups").iter().find(|group| group["id"] == id.as_str()).unwrap()["parent"].as_str().map(str::to_owned);
                found.push(id);
            }
            found
        };
        for (id, frame) in &self.groups {
            if !holds(self.frame, *frame) { faults.push(format!("group {id} leaves the frame")); }
            for node in list("nodes") {
                let (name, block) = (node["id"].as_str().unwrap(), self.boxes[node["id"].as_str().unwrap()]);
                let member = around(&node["group"]).contains(id);
                if member && !holds(*frame, block) { faults.push(format!("{name} leaves its group {id}")); }
                if !member && meet(block, *frame, 0.0) { faults.push(format!("{name} stands in the group {id} of others")); }
            }
            for (other, behind) in self.groups.range::<String, _>(..id) {
                let related = around(&json!(id)).contains(other) || around(&json!(other)).contains(id);
                if !related && meet(*frame, *behind, 0.0) { faults.push(format!("group {id} lies on group {other}")); }
            }
        }
        for edge in list("edges") {
            let id = edge["id"].as_str().unwrap();
            for pair in self.lines[id].windows(2) {
                let part = piece(pair);
                if part[2].min(part[3]) > 1.6 { faults.push(format!("{id} runs aslant")); }
                if !holds(self.frame, part) { faults.push(format!("{id} leaves the frame")); }
                for (name, block) in &self.boxes {
                    if edge["source"] != name.as_str() && edge["target"] != name.as_str() && meet(part, *block, -1.7) { faults.push(format!("{id} runs through {name}")); }
                }
            }
        }
        faults
    }

    /// Labels that do not stand free.
    fn hidden(&self) -> Vec<String> { self.covered(1.5) }

    /// The same, where a line may reach `depth` pixels into the frame of a label.
    fn covered(&self, depth: f64) -> Vec<String> {
        let mut hidden = Vec::new();
        for (id, label) in &self.labels {
            if !holds(self.frame, *label) { hidden.push(format!("the label of {id} leaves the frame")); }
            for (name, block) in &self.boxes { if meet(*label, *block, -1.0) { hidden.push(format!("the label of {id} lies on {name}")); } }
            for (other, behind) in self.labels.range::<String, _>(..id) { if meet(*label, *behind, -1.0) { hidden.push(format!("the labels of {id} and {other} lie on each other")); } }
            for (other, line) in &self.lines { if line.windows(2).any(|pair| meet(*label, piece(pair), -depth)) { hidden.push(format!("{other} runs through the label of {id}")); } }
        }
        hidden
    }

    /// Edges that miss being straight by a few pixels: they make a short step and go on in the same direction.
    fn steps(&self) -> Vec<&String> {
        let stepped = |way: &[Point]| [0, 1].iter().any(|axis| { let along = 1 - axis; (way[2][*axis] - way[1][*axis]).abs() < 19.9 && (way[1][along] - way[0][along]) * (way[3][along] - way[2][along]) > 0.0 });
        self.lines.iter().filter(|(_, line)| line.windows(4).any(stepped)).map(|(id, _)| id).collect()
    }

    /// Pairs of edges that cross each other. Edges that lead into one line do not.
    fn crossings(&self) -> Vec<String> {
        let lines: Vec<_> = self.lines.iter().collect();
        let within = |value: f64, one: f64, other: f64| value > one.min(other) + 2.0 && value < one.max(other) - 2.0;
        let cross = |one: &[Point], two: &[Point]| within(one[0][0], two[0][0], two[1][0]) && within(one[1][0], two[0][0], two[1][0]) && within(two[0][1], one[0][1], one[1][1]) && within(two[1][1], one[0][1], one[1][1]);
        let mut found = Vec::new();
        for (at, (one, line)) in lines.iter().enumerate() {
            for (other, behind) in &lines[..at] {
                if line.windows(2).any(|pair| behind.windows(2).any(|part| cross(pair, part) || cross(part, pair))) { found.push(format!("{other} and {one}")); }
            }
        }
        found
    }

    fn middle(&self, id: &str) -> Point { let [x, y, width, height] = self.boxes[id]; [x + width / 2.0, y + height / 2.0] }
}

const FRAMES: [&str; 3] = ["split/1-1", "split/2-1", "focus/full"];

fn blank(preset: &str) -> Value {
    let setup = PresentationSetup { design_preset: Some(preset.into()), ..Default::default() };
    serde_json::to_value(create_with_setup("arrange".into(), "Synthetic diagrams".into(), &setup).unwrap()).unwrap()
}

fn compose(document: &Value, input: &Value, pattern: &str) -> Result<Value, String> {
    let (graph, text) = (json!({"kind":"graph","input":input}), json!({"kind":"text","paragraphs":[{"runs":[{"text":"One sentence says what the diagram shows."}]}]}));
    let slots = match pattern { "split/1-1" => json!({"left":graph,"right":text}), "split/2-1" => json!({"primary":graph,"support":text}), _ => json!({"primary":graph}) };
    execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],
        "operations":[{"op":"compose_slide","slide_id":"slide-1","id":"c","spec":{"title":"A diagram without coordinates","pattern":{"id":pattern},"slots":slots}}]})).map_err(|error| error.to_string())
}

/// The IDs that the diagram has on its slide, by its slot.
const PLACES: [&str; 2] = ["c-primary", "c-left"];

fn drawn(result: &Value) -> Drawing {
    let elements = result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap();
    Drawing::of(elements.iter().find(|element| PLACES.contains(&element["id"].as_str().unwrap())).unwrap())
}

fn stored(result: &Value) -> &Value {
    let parts = result["document"]["parts"].as_array().unwrap();
    &parts.iter().find(|part| PLACES.contains(&part["element_id"].as_str().unwrap())).unwrap()["spec"]["data"]["graph"]
}

fn look(frame: usize) {
    let document = blank("trust");
    for Sample { name, input, crossings, narrowest, divided } in samples() {
        let result = match compose(&document, &input, FRAMES[frame]) {
            Ok(result) => result,
            Err(error) => {
                assert!(frame < narrowest, "{name} in {}: {error}", FRAMES[frame]);
                assert!(error.contains("does not fit") && error.contains("give the diagram a larger place, fewer nodes or shorter labels"), "{name} in {}: {error}", FRAMES[frame]);
                continue;
            }
        };
        let drawing = drawn(&result);
        let place = format!("{name} in {}", FRAMES[frame]);
        assert_eq!(drawing.boxes.len(), input["nodes"].as_array().unwrap().len(), "{place}");
        assert_eq!(drawing.lines.len(), input["edges"].as_array().unwrap().len(), "{place}");
        assert_eq!(drawing.faults(&input), Vec::<String>::new(), "{place}");
        assert_eq!(drawing.hidden(), Vec::<String>::new(), "{place}");
        let mut findings = result["diagnostics"]["findings"].as_array().unwrap().clone();
        if frame < 2 { findings.retain(|finding| finding["code"] != "GRAPH_NODE_LABEL_WRAPPED" || !divided.contains(&finding["entity_id"].as_str().unwrap())); }
        assert_eq!(findings, Vec::<Value>::new(), "{place}");
        assert_eq!(drawing.steps(), Vec::<&String>::new(), "{place}");
        let crossed = drawing.crossings();
        assert!(crossed.len() <= crossings, "{place}: {crossed:?}");
        let least = drawing.sizes.values().copied().fold(f64::INFINITY, f64::min);
        assert_eq!(drawing.sizes.len(), drawing.boxes.len(), "{place}");
        assert!(least >= if frame == 2 && drawing.boxes.len() <= 12 { 16.0 } else { 12.0 }, "{place}: {least}px");
    }
}

#[test]
fn diagrams_in_the_full_width_of_a_slide_have_text_of_16_pixels_and_nothing_in_the_way() { look(2); }

#[test]
fn diagrams_in_two_thirds_of_a_slide_have_nothing_in_the_way() { look(1); }

#[test]
fn diagrams_in_a_half_of_a_slide_have_nothing_in_the_way_or_are_refused_with_advice() { look(0); }

#[test]
fn a_chain_is_one_straight_line_of_equal_boxes_and_distances() {
    let result = compose(&blank("pop"), &diagram("a One | b Two | c Three | d Four", "a>b | b>c | c>d", ""), "focus/full").unwrap();
    let drawing = drawn(&result);
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| drawing.boxes[id]);
    for block in [b, c, d] { assert_eq!((block[1], block[2], block[3]), (a[1], a[2], a[3])); }
    assert!((b[0] - a[0] - (c[0] - b[0])).abs() < 1.01 && (c[0] - b[0] - (d[0] - c[0])).abs() < 1.01, "{a:?} {b:?} {c:?} {d:?}");
    for edge in stored(&result)["edges"].as_array().unwrap() { assert_eq!((&edge["route"], &edge["source_port"], &edge["target_port"]), (&json!("straight"), &json!("right"), &json!("left"))); }
}

#[test]
fn a_chain_too_long_for_one_row_goes_on_in_the_next_and_keeps_its_text_large() {
    let words = ["Request", "Triage", "Estimate", "Approve", "Assign", "Design", "Build", "Review", "Test", "Release", "Monitor", "Close"];
    let nodes = words.iter().enumerate().map(|(at, word)| format!("n{at} {word}")).collect::<Vec<_>>().join(" | ");
    let edges = (1..words.len()).map(|at| format!("n{}>n{at}", at - 1)).collect::<Vec<_>>().join(" | ");
    let drawing = drawn(&compose(&blank("trust"), &diagram(&nodes, &edges, ""), "focus/full").unwrap());
    assert!(drawing.sizes.values().all(|size| *size >= 24.0), "{:?}", drawing.sizes);
    let rows: Vec<f64> = (0..12).map(|at| drawing.middle(&format!("n{at}"))[1]).collect();
    assert!(rows[..6].iter().all(|row| *row == rows[0]) && rows[6..].iter().all(|row| *row == rows[6]) && rows[6] > rows[0], "{rows:?}");
    assert_eq!(drawing.middle("n0")[0], drawing.middle("n6")[0], "the rows start below each other");
}

#[test]
fn a_tree_is_balanced_and_the_arrows_of_a_hub_meet_in_one_point() {
    let document = blank("trust");
    let tree = drawn(&compose(&document, &diagram("r Root | a First | b Second | c Third | a1 One | a2 Two | c1 Three | c2 Four", "r>a | r>b | r>c | a>a1 | a>a2 | c>c1 | c>c2", ""), "focus/full").unwrap());
    let level = |id: &str| tree.middle(id)[1];
    assert!((level("r") - level("b")).abs() < 1.01 && (level("a") + level("c") - 2.0 * level("b")).abs() < 2.01, "{:?}", tree.boxes);
    assert!((level("a1") + level("a2") - 2.0 * level("a")).abs() < 2.01 && (level("c1") + level("c2") - 2.0 * level("c")).abs() < 2.01, "{:?}", tree.boxes);
    let hub = drawn(&compose(&document, &diagram("a North | b East | c South | hub Hub", "a>hub | b>hub | c>hub", ""), "focus/full").unwrap());
    let ends: Vec<Point> = hub.lines.values().map(|line| *line.last().unwrap()).collect();
    assert!(ends.iter().all(|end| (end[0] - ends[0][0]).abs() < 0.01 && (end[1] - ends[0][1]).abs() < 0.01), "{ends:?}");
}

#[test]
fn many_that_hang_on_one_box_stand_on_both_sides_of_one_line() {
    let names = ["総務部", "人事部", "経理部", "法務部", "営業部", "開発部", "品質保証部", "情報システム部", "広報部", "監査室"];
    let nodes = std::iter::once("desk 総合窓口".to_owned()).chain(names.iter().enumerate().map(|(at, name)| format!("n{at} {name}"))).collect::<Vec<_>>().join(" | ");
    for (preset, out) in [("trust", true), ("trust", false), ("pop", true), ("pop", false)] {
        let edges = (0..10).map(|at| if out { format!("desk>n{at}") } else { format!("n{at}>desk") }).collect::<Vec<_>>().join(" | ");
        for pattern in FRAMES {
            let drawing = drawn(&compose(&blank(preset), &diagram(&nodes, &edges, ""), pattern).unwrap());
            let place = format!("{preset}, {pattern}, {}", if out { "from the desk" } else { "to the desk" });
            // Side by side they would have 13 pixels, and in a half of the slide no room at all.
            assert!(drawing.sizes.values().all(|size| *size >= 20.0), "{place}: {:?}", drawing.sizes);
            // In the order of the input, from left to right and then down.
            let middles: Vec<Point> = (0..10).map(|at| drawing.middle(&format!("n{at}"))).collect();
            for (at, [x, y]) in middles.iter().enumerate() {
                assert!((x - middles[at % 2][0]).abs() < 1.01 && (y - middles[at / 2 * 2][1]).abs() < 1.01 && (at < 2 || *y > middles[at - 2][1]), "{place}: {middles:?}");
            }
            let line = drawing.middle("desk")[0];
            assert!(middles[0][0] < line && line < middles[1][0], "{place}: {middles:?}");
            for (edge, points) in &drawing.lines { assert!(points.len() == 3 && (points[1][0] - line).abs() < 1.01, "{place}: {edge} {points:?}"); }
        }
    }
}

#[test]
fn what_joins_two_sides_stands_between_them_where_the_diagram_fills_its_frame() {
    let regions = diagram(
        "dns DNS | we@east Web east | ae@east API east | ww@west Web west | aw@west API west | =db Primary database | =copy Read replica",
        "dns>we | we>ae | dns>ww | ww>aw | ae>db | aw>db | db>copy replicates", "east East region | west West region",
    );
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &regions, pattern).unwrap());
        let across = usize::from(drawing.middle("dns")[0] < drawing.boxes["we"][0]);
        let between = (drawing.middle("we")[across] + drawing.middle("ww")[across]) / 2.0;
        for id in ["dns", "db", "copy"] { assert!((drawing.middle(id)[across] - between).abs() < 1.01, "{pattern}: {id} is at {}, not at {between}", drawing.middle(id)[across]); }
    }
    // The boxes on both sides of a line are equally far from it. The two lines pass the sign-in, which stands in the way of one of them.
    let names = ["総務部", "人事部", "経理部", "法務部", "営業部", "開発部", "品質保証部", "情報システム部"];
    let nodes = format!("users Users | portal@front Portal | sign@front Sign-in | {} | =log Audit log", names.iter().enumerate().map(|(at, name)| format!("n{at}@back {name}")).collect::<Vec<_>>().join(" | "));
    let edges = format!("users>portal | portal>sign | {} | portal>log", (0..8).map(|at| format!("portal>n{at}")).collect::<Vec<_>>().join(" | "));
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &diagram(&nodes, &edges, "front Front | back 部門のシステム"), pattern).unwrap());
        let ends: Vec<f64> = (2..10).map(|edge| { let [from, to] = *drawing.lines[&format!("e{edge}")].last_chunk::<2>().unwrap(); (from[0] - to[0]).abs() + (from[1] - to[1]).abs() }).collect();
        for line in ends.chunks(4) { assert!(line.iter().all(|end| (end - line[0]).abs() < 1.01), "{pattern}: {ends:?}"); }
    }
}

#[test]
fn a_copy_between_two_groups_is_a_short_arrow_between_them() {
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &regions(), pattern).unwrap());
        // Along the flow both groups take the same place.
        let along = usize::from(drawing.middle("h1")[0] == drawing.middle("a1")[0]);
        let place = |id: &str| [drawing.groups[id][along], drawing.groups[id][along + 2]];
        assert_eq!(place("east"), place("west"), "{pattern}");
        let copy = &drawing.lines["e7"];
        let gap = (drawing.groups["east"][1 - along] - drawing.groups["west"][1 - along]).abs();
        assert!(copy.len() == 2 && copy[0][along] == copy[1][along] && (copy[0][1 - along] - copy[1][1 - along]).abs() < gap, "{pattern}: {copy:?}");
    }
}

#[test]
fn groups_that_say_who_does_a_step_are_lanes_along_the_flow() {
    let drawing = drawn(&compose(&blank("trust"), &work(), "focus/full").unwrap());
    let steps = ["a", "b", "c", "d", "e", "f", "g"].map(|id| drawing.middle(id)[0]);
    assert!(steps[..6].windows(2).all(|pair| pair[1] > pair[0]), "each step stands behind the one before it: {steps:?}");
    // With the last one the work is only handed over, so it stands in its lane right beside the one before it.
    assert!((steps[5] - steps[6]).abs() < 0.01 && drawing.lines["e5"].len() == 2, "{steps:?} {:?}", drawing.lines["e5"]);
    let lanes = ["customer", "sales", "plant"].map(|id| drawing.groups[id]);
    assert!(lanes.iter().all(|lane| (lane[0], lane[2]) == (lanes[0][0], lanes[0][2])), "each lane is as long as the diagram: {lanes:?}");
    assert!(drawing.sizes.values().all(|size| *size >= 20.0), "{:?}", drawing.sizes);
}

#[test]
fn a_long_flow_with_a_short_way_out_goes_on_in_a_second_row() {
    let drawing = drawn(&compose(&blank("trust"), &incident(), "focus/full").unwrap());
    // In one row the text would have 13 pixels.
    assert!(drawing.sizes.values().all(|size| *size >= 18.0), "{:?}", drawing.sizes);
    let [first, last] = [["a", "t", "s", "w", "i"], ["c", "m", "v", "r", "p"]].map(|row| row.map(|id| drawing.boxes[id]));
    assert!(first.iter().all(|one| last.iter().all(|other| one[1] + one[3] < other[1])) && last[1][0] < first[2][0], "{:?}", drawing.boxes);
    // The arrows to the second row run around everything, so the way out stays on the side at which it left.
    for edge in ["e4", "e5", "e11"] { let line = &drawing.lines[edge]; assert!(line.iter().any(|point| point[0] > first[4][0] + first[4][2]) && line.iter().any(|point| point[0] < last[0][0]), "{edge}: {line:?}"); }
}

#[test]
fn an_answer_stands_next_to_its_decision_and_a_way_back_runs_around() {
    let input = diagram("draft Write a draft | ?ok Is it complete? | send Send it | fix Correct it", "draft>ok | ok>send Yes | ok>fix No | fix>draft", "");
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &input, pattern).unwrap());
        for (edge, target) in [("e1", "send"), ("e2", "fix")] {
            let label = drawing.labels[edge];
            let far = |id: &str| { let block = drawing.boxes[id]; [0, 1].map(|axis| (block[axis] - label[axis] - label[axis + 2]).max(label[axis] - block[axis] - block[axis + 2]).max(0.0)).iter().sum::<f64>() };
            assert!(far("ok") <= far(target) + 12.0, "{pattern}: {edge} is {} from its decision and {} from {target}", far("ok"), far(target));
        }
        assert_eq!(drawing.crossings(), Vec::<String>::new(), "{pattern}");
    }
}

#[test]
fn every_answer_leaves_its_decision_at_a_corner_of_its_own() {
    for (input, decisions) in [(shipping(), ["ok", "t"].as_slice()), (alarm(), &["q"])] {
        for (preset, pattern) in ["trust", "pop"].iter().flat_map(|preset| FRAMES.map(|pattern| (*preset, pattern))) {
            let drawing = drawn(&compose(&blank(preset), &input, pattern).unwrap());
            for decision in decisions {
                let [left, top, width, height] = drawing.boxes[*decision];
                let corners = [[left + width / 2.0, top], [left + width, top + height / 2.0], [left + width / 2.0, top + height], [left, top + height / 2.0]];
                let mut taken = Vec::new();
                for edge in input["edges"].as_array().unwrap().iter().filter(|edge| edge["source"] == *decision) {
                    let id = edge["id"].as_str().unwrap();
                    let start = drawing.lines[id][0];
                    let corner = corners.iter().position(|corner| (0..2).all(|axis| (corner[axis] - start[axis]).abs() < 1.0));
                    assert!(corner.is_some() && !taken.contains(&corner), "{preset}, {pattern}: {id} leaves {decision} at {start:?}, and the corners are {corners:?}");
                    taken.push(corner);
                }
            }
        }
    }
}

#[test]
fn a_step_for_one_of_two_answers_stands_beside_its_decision() {
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &questions(), pattern).unwrap());
        for (decision, step) in [("a", "e"), ("b", "f"), ("c", "g")] {
            let (one, other) = (drawing.middle(decision), drawing.middle(step));
            let apart = [0, 1].map(|axis| (one[axis] - other[axis]).abs());
            assert!(apart[0].min(apart[1]) < 1.0 && apart[0].max(apart[1]) > 40.0, "{pattern}: {decision} at {one:?} and {step} at {other:?}");
        }
    }
}

#[test]
fn an_answer_that_ends_the_matter_stands_beside_its_decision() {
    for (preset, pattern) in ["trust", "pop"].iter().flat_map(|preset| FRAMES.map(|pattern| (*preset, pattern))) {
        let drawing = drawn(&compose(&blank(preset), &exits(), pattern).unwrap());
        for (decision, exit) in [("o", "kp"), ("c", "sa"), ("r", "rh")] {
            let (one, other) = (drawing.middle(decision), drawing.middle(exit));
            let apart = [0, 1].map(|axis| (one[axis] - other[axis]).abs());
            assert!(apart[0].min(apart[1]) < 1.0 && apart[0].max(apart[1]) > 40.0, "{preset}, {pattern}: {decision} at {one:?} and {exit} at {other:?}");
        }
    }
}

#[test]
fn an_arrow_into_a_store_does_not_end_where_others_begin() {
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &platform(), pattern).unwrap());
        let (end, start) = (*drawing.lines["e6"].last().unwrap(), drawing.lines["e7"][0]);
        assert!((end[0] - start[0]).abs().max((end[1] - start[1]).abs()) > 20.0, "{pattern}: e6 ends at {end:?}, and e7 begins at {start:?}");
    }
}

#[test]
fn a_standby_stands_level_with_its_original() {
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &zones(), pattern).unwrap());
        assert_eq!(drawing.lines["e7"].len(), 2, "{pattern}: {:?}", drawing.lines["e7"]);
        let apart = [0, 1].map(|axis| (drawing.middle("d1")[axis] - drawing.middle("d2")[axis]).abs());
        assert!(apart[0].min(apart[1]) < 1.0, "{pattern}: the copy is {apart:?} away");
    }
}

#[test]
fn a_decision_is_as_wide_as_its_question_needs() {
    let share = |question: &str| {
        let input = diagram(&format!("a Order | ?q {question} | b Ship | c Refuse | d Report"), "a>q | q>b Yes | q>c No | b>d", "");
        let drawing = drawn(&compose(&blank("trust"), &input, "split/2-1").unwrap());
        assert!(drawing.sizes["q"] >= 20.0, "{question}: {:?}", drawing.sizes);
        drawing.boxes["q"][2] / drawing.boxes["a"][2]
    };
    // Every font gives these characters the same width.
    let (short, long) = (share("Ok?"), share("別の地域への複製は必要？"));
    assert!((short - 1.25).abs() < 0.03 && long > 1.4 && long <= 1.76, "{short} and {long}");
}

#[test]
fn arrows_from_above_come_down_beside_the_heading_of_a_group() {
    let mut input = diagram("a Portal | b Batch | c@net API | d@net Data | x Audit", "a>b | b>c | a>c | b>x | c>d", "net Private subnet");
    input["direction"] = json!("down");
    for pattern in FRAMES {
        let drawing = drawn(&compose(&blank("trust"), &input, pattern).unwrap());
        let [left, top, ..] = drawing.groups["net"];
        // The heading has 14 characters of 18 pixels, which are 0.6 times as wide on average.
        let heading = left + 14.0 * 18.0 * 0.6;
        for edge in ["e1", "e2"] {
            let [from, to] = *drawing.lines[edge].last_chunk::<2>().unwrap();
            assert!((from[0] - to[0]).abs() < 0.01 && from[1] < top && to[1] > top && to[0] > heading, "{pattern}: {edge} comes down at {to:?}, and the heading ends at {heading}");
        }
    }
}

#[test]
fn boxes_of_a_kind_have_one_size_and_given_sizes_stay() {
    let mut input = diagram("a A | b A much longer name of a box | ?c Is it so? | d D", "a>b | b>c | c>d", "");
    let drawing = drawn(&compose(&blank("trust"), &input, "focus/full").unwrap());
    let size = |drawing: &Drawing, id: &str| { let [_, _, width, height] = drawing.boxes[id]; [width, height] };
    assert_eq!(size(&drawing, "a"), size(&drawing, "b"));
    assert_eq!(size(&drawing, "a"), size(&drawing, "d"));
    input["nodes"][3]["width"] = json!(240);
    input["nodes"][3]["height"] = json!(64);
    input["nodes"][3]["font_size"] = json!(14);
    let positioned = execute_request(json!({"op":"layout_graph","input":input})).unwrap();
    let node = &positioned["nodes"][3];
    assert!((node["width"].as_f64().unwrap() - 240.0).abs() < 1e-6 && (node["height"].as_f64().unwrap() - 64.0).abs() < 1e-6, "{node}");
    assert_eq!(node["font_size"], 14.0);
}

#[test]
fn a_title_takes_room_only_where_the_slide_shows_it() {
    let mut input = diagram("a One | b Two | c Three", "a>b | b>c", "");
    let document = blank("trust");
    let untitled = compose(&document, &input, "focus/full").unwrap();
    assert_eq!(stored(&untitled)["show_title"], false, "nothing is shown of an empty title, so no part of the canvas is kept for it");
    input["title"] = json!("Three steps");
    let titled = compose(&document, &input, "focus/full").unwrap();
    assert!(stored(&titled).get("show_title").is_none(), "a band that is shown is the default");
    // The band is 88 of 512 units high, and the diagram stands below it.
    let (drawing, frame) = (drawn(&titled), drawn(&titled).frame);
    assert!(drawing.boxes.values().all(|block| block[1] >= frame[1] + frame[3] * 88.0 / 512.0 - 0.6), "{:?}", drawing.boxes);
    // Without a slide nobody knows yet whether there will be a title.
    input["title"] = json!("");
    let alone = execute_request(json!({"op":"layout_graph","input":input})).unwrap();
    assert!(alone["nodes"].as_array().unwrap().iter().all(|node| node["y"].as_f64().unwrap() >= 88.0), "{alone}");
}

#[test]
fn the_direction_is_the_one_that_was_asked_for() {
    let mut input = diagram("a One | b Two | c Three", "a>b | b>c", "");
    for (direction, axis) in [("right", 0), ("down", 1)] {
        input["direction"] = json!(direction);
        for pattern in FRAMES {
            let drawing = drawn(&compose(&blank("trust"), &input, pattern).unwrap());
            let [a, b, c] = ["a", "b", "c"].map(|id| drawing.middle(id));
            assert!(a[axis] < b[axis] && b[axis] < c[axis] && a[1 - axis] == b[1 - axis] && b[1 - axis] == c[1 - axis], "{direction} in {pattern}: {a:?} {b:?} {c:?}");
        }
    }
}

#[test]
fn columns_still_fill_a_grid_and_so_do_nodes_without_edges() {
    let edged = diagram("a One | b Two | c Three | d Four", "a>b | b>c", "");
    let mut grid = edged.clone(); grid["columns"] = json!(3);
    let layout = |input: &Value| execute_request(json!({"op":"layout_graph","input":input})).unwrap();
    assert_ne!(layout(&edged), layout(&grid));
    let positioned = layout(&grid);
    assert_eq!([&positioned["nodes"][0]["y"], &positioned["nodes"][1]["y"], &positioned["nodes"][2]["y"]].map(|y| y == &positioned["nodes"][0]["y"]), [true; 3]);
    assert!(positioned["nodes"][3]["y"].as_f64() > positioned["nodes"][0]["y"].as_f64());
    assert!(positioned.get("arranged").is_none(), "a grid is drawn as before");
    let alone = diagram("a One | b Two | c Three | d Four", "", "");
    let mut columned = alone.clone(); columned["columns"] = json!(3);
    assert_eq!(layout(&alone), layout(&columned));
}

#[test]
fn arranging_a_graph_anew_keeps_sizes_words_and_colors_and_can_be_undone() {
    let messy = json!({"version":1,"title":"Existing diagram","show_title":false,"nodes":[
        {"id":"a","label":"Orders","x":700,"y":300,"width":180,"height":72,"fill":"FFF2CC","stroke":"BF9000","font_size":17},
        {"id":"b","label":"Stock","x":60,"y":80,"width":150,"height":64,"group":"inner"},
        {"id":"c","label":"Delivery","x":380,"y":330,"width":150,"height":64,"kind":"cylinder"},
        {"id":"d","label":"Mail","detail":"Tells the customer","x":80,"y":330,"width":170,"height":90}],
        "edges":[{"id":"one","source":"a","target":"b","label":"reserve","color":"C00000","dashed":true,"source_offset":0.25,"label_placement":{"position":0.5,"side":"below","offset":8,"on_overlap":"error"}},
            {"id":"two","source":"b","target":"c","route":"manual","waypoints":[[340,112],[340,362]],"source_port":"right","target_port":"left"},{"id":"three","source":"c","target":"d"}],
        "groups":[{"id":"outer","label":"Warehouse","x":20,"y":0,"width":300,"height":200},{"id":"inner","label":"Shelves","parent":"outer","x":40,"y":44,"width":250,"height":140,"header_height":28,"header_font_size":12}]});
    let document = blank("trust");
    let apply = |document: &Value, operation: Value| execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[operation]})).unwrap();
    let added = apply(&document, json!({"op":"add_graph","slide_id":"slide-1","id":"flow","spec":messy}));
    let arranged = execute_request(json!({"op":"apply_graph","document":added["document"],"expected_revision":added["document"]["revision"],"slide_id":"slide-1","id":"flow","operations":[{"op":"arrange","direction":"right"}]})).unwrap();
    let graph = &arranged["document"]["parts"][0]["spec"]["data"]["graph"];
    let before = &added["document"]["parts"][0]["spec"]["data"]["graph"];
    for (node, old) in graph["nodes"].as_array().unwrap().iter().zip(before["nodes"].as_array().unwrap()) {
        for field in ["id", "label", "detail", "fill", "stroke", "color", "font_size", "kind", "group"] { assert_eq!(node[field], old[field], "{field}"); }
        for field in ["width", "height"] { assert!((node[field].as_f64().unwrap() - old[field].as_f64().unwrap()).abs() < 1e-6, "{field}: {node}"); }
    }
    for (edge, old) in graph["edges"].as_array().unwrap().iter().zip(before["edges"].as_array().unwrap()) { for field in ["id", "source", "target", "label", "color", "dashed"] { assert_eq!(edge[field], old[field], "{field}"); } }
    assert_eq!(graph["edges"][0]["label_placement"]["on_overlap"], "error", "what is to happen on an overlap is the author's decision");
    assert_eq!(arranged["diagnostics"]["findings"], json!([]));
    let element = |result: &Value| result["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "flow").unwrap().clone();
    let drawing = Drawing::of(&element(&arranged));
    assert_eq!(drawing.faults(&messy), Vec::<String>::new());
    assert_eq!(drawing.hidden(), Vec::<String>::new());
    assert!(drawing.middle("a")[0] < drawing.middle("b")[0] && drawing.middle("b")[0] < drawing.middle("c")[0] && drawing.middle("c")[0] < drawing.middle("d")[0]);
    let undone = execute_request(json!({"op":"undo_transaction","document":arranged["document"],"expected_revision":arranged["document"]["revision"],"receipt":arranged["receipt"]})).unwrap();
    assert_eq!(undone["document"]["deck"], added["document"]["deck"]);
    assert_eq!(undone["document"]["parts"], added["document"]["parts"]);
    // Asked again, the graph stays as it is.
    let transform = |spec: &Value| execute_request(json!({"op":"transform_graph","spec":spec,"operations":[{"op":"arrange","direction":"right"}]})).unwrap();
    let once = transform(&messy);
    assert_eq!(once, transform(&messy));
    assert_eq!(once, transform(&once));
}

#[test]
fn an_arranged_graph_survives_the_file_and_can_be_changed_by_hand() {
    let input = diagram("a@in Orders | ?b Is it in stock? | c Pack it | d Order more", "a>b | b>c Yes | b>d No | d>b", "in Entrance");
    let result = compose(&blank("trust"), &input, "focus/full").unwrap();
    let exported = execute_request(json!({"op":"export_presentation","document":result["document"]})).unwrap();
    let opened = execute_request(json!({"op":"open_presentation","id":"again","base64":exported["base64"]})).unwrap();
    assert_eq!(stored(&opened), stored(&result));
    let document = &opened["document"];
    let moved = execute_request(json!({"op":"apply_graph","document":document,"expected_revision":document["revision"],"slide_id":"slide-1","id":"c-primary","operations":[{"op":"move","ids":["c"],"dx":0,"dy":-16}]})).unwrap();
    let (before, after) = (drawn(&result), drawn(&moved));
    assert_eq!(before.boxes["a"], after.boxes["a"], "the other boxes stay");
    assert!(after.boxes["c"][1] < before.boxes["c"][1] - 4.0);
}

#[test]
fn what_cannot_be_arranged_is_refused_with_what_to_do() {
    let input = diagram("a@g One | b Two", "a>b", "g Group");
    let refuse = |change: &dyn Fn(&mut Value)| { let mut changed = input.clone(); change(&mut changed); execute_request(json!({"op":"layout_graph","input":changed})).unwrap_err().to_string() };
    let says = |error: String, words: &[&str]| for word in words { assert!(error.contains(word), "{word:?} is missing: {error}"); };
    says(refuse(&|input| input["columns"] = json!(2)), &["columns", "leave columns out", "leave the groups out"]);
    says(refuse(&|input| { input["columns"] = json!(2); input["direction"] = json!("down"); input["groups"] = json!([]); input["nodes"][0].as_object_mut().unwrap().remove("group"); }), &["columns", "leave direction out"]);
    says(refuse(&|input| input["direction"] = json!("up")), &["up", "right", "down"]);
    says(refuse(&|input| input["nodes"][1]["group"] = json!("other")), &["unknown graph group 'other'", "g"]);
    says(refuse(&|input| { input["groups"].as_array_mut().unwrap().push(json!({"id":"empty","label":"Empty"})); }), &["empty", "no node stands in this group"]);
    says(refuse(&|input| input["groups"][0]["parent"] = json!("g")), &["group"]);
    says(refuse(&|input| input["groups"][0]["id"] = json!("a")), &["duplicate"]);
    says(refuse(&|input| { input["edges"][0]["route"] = json!("manual"); input["edges"][0]["waypoints"] = json!([[10, 10]]); }), &["e0", "leave route and waypoints out"]);
    says(refuse(&|input| input["edges"][0]["target"] = json!("a")), &["e0"]);
    for (field, value) in [("columns", Value::Null), ("direction", Value::Null), ("groups", Value::Null)] { says(refuse(&|input| input[field] = value.clone()), &["null"]); }
    let long = |count: usize| (0..count).map(|at| format!("n{at} A name of the box that is far too long for its place on the slide, number {at}")).collect::<Vec<_>>().join(" | ");
    let crowded = diagram(&long(40), &(1..40).map(|at| format!("n{}>n{at}", at / 2)).collect::<Vec<_>>().join(" | "), "");
    says(compose(&blank("trust"), &crowded, "split/1-1").unwrap_err(), &["does not fit", "give the diagram a larger place, fewer nodes or shorter labels"]);
}

#[test]
fn an_edge_through_a_box_is_reported_and_one_that_ends_there_is_not() {
    let spec = |middle: f64| json!({"version":1,"title":"Three boxes","show_title":false,"nodes":[{"id":"a","label":"One","x":40,"y":200},{"id":"b","label":"Two","x":440,"y":middle},{"id":"c","label":"Three","x":840,"y":200}],
        "edges":[{"id":"past","source":"a","target":"c"},{"id":"first","source":"a","target":"b"}]});
    let findings = |spec: Value| {
        let document = blank("trust");
        let result = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":0,"expected_hash":document["hash"],"operations":[{"op":"add_graph","slide_id":"slide-1","id":"flow","spec":spec}]})).unwrap();
        result["diagnostics"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "GRAPH_EDGE_THROUGH_NODE").cloned().collect::<Vec<_>>()
    };
    let through = findings(spec(200.0));
    assert_eq!(through.len(), 1, "{through:?}");
    assert_eq!((&through[0]["severity"], &through[0]["entity_id"], &through[0]["graph_id"]), (&json!("warning"), &json!("past"), &json!("flow")));
    assert!(through[0]["message"].as_str().unwrap().contains("'b'") || through[0]["message"].as_str().unwrap().contains("b"), "{}", through[0]);
    assert_eq!(findings(spec(380.0)), Vec::<Value>::new());
    // A box on which one of the ends stands is no obstacle: the arrow has to leave it.
    let mut ground = spec(380.0);
    ground["nodes"].as_array_mut().unwrap().insert(0, json!({"id":"ground","label":"Ground","x":20,"y":180,"width":320,"height":160}));
    assert_eq!(findings(ground), Vec::<Value>::new());
}

/// Dice with a fixed seed.
struct Dice(u64);
impl Dice {
    fn new(seed: u64) -> Self { let mut dice = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678_9ABC_DEF1); for _ in 0..4 { dice.below(1); } dice }
    fn below(&mut self, limit: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 20) as usize % limit.max(1) }
    fn chance(&mut self, percent: usize) -> bool { self.below(100) < percent }
}

/// Any diagram of 2 to 14 boxes: with cycles, double edges, boxes on their own, groups in groups, labels and every shape.
fn anything(seed: u64) -> Value {
    let mut dice = Dice::new(seed);
    let words = ["注文", "在庫の確認", "API", "Web app", "申請書を作成する", "Database", "承認", "Notify the team", "メール", "お客様に回答する", "Log", "請求書の発行", "Sign-in", "Queue", "分析"];
    let notes = ["Yes", "No", "はい", "いいえ", "再提出", "HTTPS", "結果を保存", "every night"];
    let headings = ["公開層", "Private subnet", "データ", "Operations"];
    let count = 2 + dice.below(13);
    let groups = if dice.chance(35) { 1 + dice.below(4) } else { 0 };
    // Neighbors in the order of the input stand in one group, as an author would write them.
    let size = (count / (groups + 1)).max(1);
    let homes: Vec<Option<usize>> = (0..count).map(|at| Some(at / size).filter(|group| *group < groups && !dice.chance(10))).collect();
    let used: Vec<usize> = (0..groups).filter(|group| homes.contains(&Some(*group))).collect();
    let nested = dice.chance(40);
    let groups: Vec<Value> = used.iter().enumerate().map(|(at, group)| {
        let mut entry = json!({"id":format!("g{group}"),"label":headings[*group]});
        if nested && at > 0 && dice.chance(60) { entry["parent"] = json!(format!("g{}", used[0])); }
        entry
    }).collect();
    let (labelled, forward) = (dice.chance(30), dice.chance(70));
    let nodes: Vec<Value> = homes.iter().enumerate().map(|(at, home)| {
        let kind = ["diamond", "cylinder", "ellipse", "rounded_rectangle", "cloud"].get(dice.below(14)).copied().unwrap_or("rectangle");
        let mut node = json!({"id":format!("n{at}"),"label":words[dice.below(words.len())],"kind":kind});
        if let Some(home) = home { node["group"] = json!(format!("g{home}")); }
        node
    }).collect();
    let edges: Vec<Value> = (0..count - 1 + dice.below(count * 7 / 10 + 1)).map(|at| {
        let (mut from, mut to) = if at + 1 < count && dice.chance(85) { (if dice.chance(60) { at } else { dice.below(at + 1) }, at + 1) } else { (dice.below(count), dice.below(count)) };
        if from == to { to = (to + 1) % count; }
        if forward && from > to && !dice.chance(20) { std::mem::swap(&mut from, &mut to); }
        json!({"id":format!("e{at}"),"source":format!("n{from}"),"target":format!("n{to}"),"label":if labelled && dice.chance(60) { notes[dice.below(notes.len())] } else { "" }})
    }).collect();
    let mut input = json!({"version":1,"title":"","show_title":false,"nodes":nodes,"edges":edges});
    if !groups.is_empty() { input["groups"] = json!(groups); }
    match dice.below(4) { 0 => input["direction"] = json!("right"), 1 => input["direction"] = json!("down"), _ => {} }
    input
}

/// The same with 6 to 12 more boxes that hang on one of the others alone, outside or inside its groups.
fn hub(seed: u64) -> Value {
    let (mut input, mut dice) = (anything(seed), Dice::new(seed + 5000));
    let count = input["nodes"].as_array().unwrap().len();
    let (hub, out, home) = (dice.below(count), dice.chance(70), input["nodes"][dice.below(count)]["group"].clone());
    for leaf in 0..6 + dice.below(7) {
        let name = ["総務部", "Legal affairs", "情報システム部", "Sales"][dice.below(4)];
        let mut node = json!({"id":format!("leaf{leaf}"),"label":name});
        if !home.is_null() { node["group"] = home.clone(); }
        input["nodes"].as_array_mut().unwrap().push(node);
        let [from, to] = if out { [format!("n{hub}"), format!("leaf{leaf}")] } else { [format!("leaf{leaf}"), format!("n{hub}")] };
        input["edges"].as_array_mut().unwrap().push(json!({"id":format!("hub{leaf}"),"source":from,"target":to,"label":if dice.chance(10) { "HTTPS" } else { "" }}));
    }
    input
}

#[test]
fn whatever_the_graph_no_box_lies_on_another_and_no_edge_runs_through_one() {
    let refused = nothing_lies_on_anything((1..=300).map(|seed| (seed, anything(seed))));
    assert!(refused.len() <= 30, "{} of 300 diagrams found no place: {refused:?}", refused.len());
}

#[test]
fn whatever_hangs_on_a_box_in_great_number_does_not_lie_on_the_rest() {
    // These have up to 26 boxes, too many for the canvas at a size that one can read.
    let refused = nothing_lies_on_anything((1..=120).map(|seed| (seed, hub(seed))));
    assert!(refused.len() <= 35, "{} of 120 diagrams found no place: {refused:?}", refused.len());
}

/// Draws the diagrams, each with its seed, and returns the seeds of those that were refused.
fn nothing_lies_on_anything(inputs: impl Iterator<Item = (u64, Value)>) -> Vec<u64> {
    let mut refused = Vec::new();
    for (seed, input) in inputs {
        let spec = match execute_request(json!({"op":"layout_graph","input":input})) {
            Ok(spec) => spec,
            Err(error) => {
                assert!(error.to_string().contains("give the diagram a larger place, fewer nodes or shorter labels"), "seed {seed}: {error}");
                refused.push(seed);
                continue;
            }
        };
        if seed % 10 == 0 { assert_eq!(spec, execute_request(json!({"op":"layout_graph","input":input})).unwrap(), "seed {seed} is drawn in two ways"); }
        let created = execute_request(json!({"op":"create_graph","id":"any","spec":spec})).unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        let drawing = Drawing::of(if created["children"].is_array() { &created } else { &created["element"] });
        assert_eq!(drawing.faults(&input), Vec::<String>::new(), "seed {seed}");
    }
    refused
}


/// Two and three arrows between the same two boxes have ends of their own at both, whatever the second box is, and their labels stand free.
#[test]
fn arrows_between_the_same_two_boxes_stand_side_by_side_at_every_shape() {
    let document = blank("trust");
    for kind in ["rounded_rectangle", "cylinder", "cloud", "diamond", "ellipse"] {
        for (direction, across) in [("right", 1), ("down", 0)] {
            for count in [2, 3] {
                let mut input = diagram("a Order service | b Orders", &["a>b writes", "b>a reads", "a>b locks"][..count].join(" | "), "");
                input["nodes"][1]["kind"] = json!(kind);
                input["direction"] = json!(direction);
                let result = compose(&document, &input, "focus/full").unwrap_or_else(|error| panic!("{kind} {direction} {count}: {error}"));
                let drawing = drawn(&result);
                assert_eq!((drawing.faults(&input), drawing.hidden()), (vec![], vec![]), "{kind} {direction} {count}");
                assert_eq!(result["diagnostics"]["findings"], json!([]), "{kind} {direction} {count}");
                let mut places: Vec<f64> = drawing.lines.values().map(|line| line[0][across]).collect();
                places.sort_by(f64::total_cmp);
                assert!(places.windows(2).all(|pair| pair[1] - pair[0] >= 12.0), "{kind} {direction} {count}: {places:?}");
            }
        }
    }
}

/// One character is enough for a label, such as the number of a step.
#[test]
fn a_label_may_have_one_character() {
    let document = blank("trust");
    for label in ["1", "i", "Y", "*", "①", "は"] {
        for direction in [None, Some("right"), Some("down")] {
            let mut input = diagram("a Order | b Check | c Ship", &format!("a>b {label} | b>c {label}"), "");
            if let Some(direction) = direction { input["direction"] = json!(direction); }
            for pattern in FRAMES {
                let result = compose(&document, &input, pattern).unwrap_or_else(|error| panic!("{label} {direction:?} {pattern}: {error}"));
                let drawing = drawn(&result);
                assert_eq!((drawing.labels.len(), drawing.faults(&input), drawing.hidden()), (2, vec![], vec![]), "{label} {direction:?} {pattern}");
            }
        }
    }
}

/// The findings about the labels of a graph and its drawing.
fn labelled(spec: &Value) -> (Drawing, Vec<String>) {
    let created = execute_request(json!({"op":"create_graph","id":"any","spec":spec,"include_diagnostics":true})).unwrap();
    let findings = created["diagnostics"]["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "GRAPH_LABEL_OVERLAP").map(|finding| finding["entity_id"].as_str().unwrap().to_owned()).collect();
    (Drawing::of(&created["element"]), findings)
}

/// A label for which there is no free place stays where it is, and the answer names it.
#[test]
fn a_label_that_stands_in_the_way_is_told() {
    let mut input = diagram("a Client | b Server", "a>b request | a>b authentication | b>a answer", "");
    input["title"] = json!("Graph"); input["show_title"] = json!(false); input["direction"] = json!("down");
    let narrow = execute_request(json!({"op":"layout_graph","input":input})).unwrap();
    let mut inputs = vec![(0, narrow)];
    for seed in 1..=300 {
        let input = anything(seed);
        if input["edges"].as_array().unwrap().iter().all(|edge| edge["label"] == "") { continue; }
        if let Ok(spec) = execute_request(json!({"op":"layout_graph","input":input})) { inputs.push((seed, spec)); }
    }
    assert!(inputs.len() > 60);
    let mut seen = 0;
    for (seed, spec) in &inputs {
        let (drawing, told) = labelled(spec);
        // Around its words, a label has 4 pixels of air.
        for fault in drawing.covered(5.5) {
            seen += 1;
            assert!(fault.split(' ').any(|word| told.iter().any(|edge| edge == word)), "seed {seed}: {fault}, told is {told:?}");
        }
    }
    assert!(seen > 0, "without such a label this test says nothing");
}

/// What `layout_graph` answers can be added to a deck of every design, whose fonts have other widths, also where it knew nothing of the design.
#[test]
fn an_arranged_graph_has_room_for_the_words_of_every_design() {
    let details = diagram("a 申請フォーム | b 承認ワークフロー | c 台帳", "a>b 申請番号を付ける | b>c 結果を保存", "");
    let inputs = [regions(), shipping(), payment(), platform(), detailed(details, &["利用者が用件と期限を書く", "部門長と情報システム部が順に見る", "だれがいつ認めたかを残す"])];
    let words = |spec: &Value| (spec["nodes"].as_array().unwrap().iter().map(|node| node["id"].clone()).collect::<Vec<_>>(), spec["edges"].as_array().unwrap().iter().map(|edge| edge["label"].clone()).collect::<Vec<_>>());
    for preset in ["public", "minimal", "stylish", "pop", "dynamic", "trust", "luxury"] {
        let document = blank(preset);
        let theme = &document["deck"]["design"]["theme"];
        for (at, input) in inputs.iter().enumerate() {
            let mut input = input.clone();
            input["title"] = json!("Graph"); input["show_title"] = json!(false);
            for theme in [None, Some(theme)] {
                let mut request = json!({"op":"layout_graph","input":input});
                if let Some(theme) = theme { request["theme"] = theme.clone(); }
                let spec = execute_request(request).unwrap_or_else(|error| panic!("{preset} {at}: {error}"));
                let added = execute_request(json!({"op":"apply_operations","document":document,"expected_revision":document["revision"],"expected_hash":document["hash"],"operations":[{"op":"add_graph","slide_id":"slide-1","id":"flow","spec":spec}]}))
                    .unwrap_or_else(|error| panic!("{preset} {at} {}: {error}", theme.is_some()));
                assert_eq!(words(&added["document"]["parts"][0]["spec"]["data"]["graph"]), words(&spec));
                let drawing = Drawing::of(added["document"]["deck"]["slides"][0]["elements"].as_array().unwrap().iter().find(|element| element["id"] == "flow").unwrap());
                assert_eq!((drawing.faults(&input), drawing.hidden()), (vec![], vec![]), "{preset} {at} {}", theme.is_some());
                // Arranged for the deck, no text has to get smaller than the diagram says.
                if theme.is_some() { assert_eq!(added["diagnostics"]["findings"], json!([]), "{preset} {at}"); }
            }
        }
    }
}
