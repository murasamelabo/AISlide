use super::fit::Fit;
use super::{checklist, checks, code, milestones, org_chart, pros_cons, quadrant, schedule, stack, swot, Drawing, PartData, PartOverflow, PartSpec};
use crate::{design::Theme, Result};
use serde_json::{json, Value};

/// The native presets that lay themselves out through `Fit`, each in a file of its own: what `briefing`, the catalog and the alternative
/// texts ask of them. A new preset of this kind is added here, in `briefing::PRESETS` and `briefing::kind`, and in `PartData`.
pub(super) fn validate(data: &PartData) -> Result<()> {
    match data {
        PartData::Schedule { .. } => schedule::validate(data),
        PartData::Milestones { events, spacing } => { crate::ids::check_part(data)?; milestones::validate(events, *spacing) }
        PartData::Checks { .. } => checks::validate(data),
        PartData::Quadrant { .. } => quadrant::validate(data),
        PartData::Swot { .. } => swot::validate(data),
        PartData::ProsCons { .. } => pros_cons::validate(data),
        PartData::Checklist { .. } => checklist::validate(data),
        PartData::Stack { .. } => stack::validate(data),
        PartData::OrgChart { .. } => org_chart::validate(data),
        PartData::Code { .. } => code::validate(data),
        _ => Ok(()),
    }
}

/// The texts and entries of a part that its body of `width` x `height` does not hold, with what it holds. Asked before drawing, so that a
/// message names the capacity of the figure. Empty for a part that fits and for the other presets.
pub(super) fn refusals(spec: &PartSpec, width: f64, height: f64, theme: &Theme) -> Result<Vec<PartOverflow>> {
    let fit = Fit::new(theme);
    match &spec.data {
        PartData::Schedule { .. } => schedule::refusals(spec, width, height, &fit),
        PartData::Milestones { .. } => milestones::refusals(spec, width, height, &fit),
        PartData::Checks { .. } => checks::refusals(spec, width, height, &fit),
        PartData::Quadrant { .. } => quadrant::refusals(spec, width, height, &fit),
        PartData::Swot { .. } => swot::refusals(spec, width, height, &fit),
        PartData::ProsCons { .. } => pros_cons::refusals(spec, width, height, &fit),
        PartData::Checklist { .. } => checklist::refusals(spec, width, height, &fit),
        PartData::Stack { .. } => stack::refusals(spec, width, height, &fit),
        PartData::OrgChart { .. } => org_chart::refusals(spec, width, height, &fit),
        PartData::Code { .. } => code::refusals(spec, width, height, &fit),
        _ => Ok(Vec::new()),
    }
}

/// Draws a part of these presets into `body`; `false` where the part is of another preset.
pub(super) fn render(drawing: &mut Drawing, spec: &PartSpec, body: [f64; 4], theme: &Theme) -> Result<bool> {
    let fit = Fit::new(theme);
    match &spec.data {
        PartData::Schedule { .. } => schedule::render(drawing, spec, body, &fit)?,
        PartData::Milestones { .. } => milestones::render(drawing, spec, body, &fit)?,
        PartData::Checks { .. } => checks::render(drawing, spec, body, &fit)?,
        PartData::Quadrant { .. } => quadrant::render(drawing, spec, body, &fit)?,
        PartData::Swot { .. } => swot::render(drawing, spec, body, &fit)?,
        PartData::ProsCons { .. } => pros_cons::render(drawing, spec, body, &fit)?,
        PartData::Checklist { .. } => checklist::render(drawing, spec, body, &fit)?,
        PartData::Stack { .. } => stack::render(drawing, spec, body, &fit)?,
        PartData::OrgChart { .. } => org_chart::render(drawing, spec, body, &fit)?,
        PartData::Code { .. } => code::render(drawing, spec, body, &fit)?,
        _ => return Ok(false),
    };
    Ok(true)
}

/// What the alternative text of a part says after its title, in place of the list of its labels; empty for the other presets.
pub(super) fn sentences(spec: &PartSpec, japanese: bool) -> Vec<String> {
    match &spec.data {
        PartData::Schedule { .. } => schedule::sentences(spec, japanese),
        PartData::Milestones { events, spacing } => milestones::sentences(events, *spacing, japanese),
        PartData::Checks { .. } => checks::sentences(spec, japanese),
        PartData::Quadrant { .. } => quadrant::sentences(spec, japanese),
        PartData::Swot { .. } => swot::sentences(spec, japanese),
        PartData::ProsCons { .. } => pros_cons::sentences(spec, japanese),
        PartData::Checklist { .. } => checklist::sentences(spec, japanese),
        PartData::Stack { .. } => stack::sentences(spec, japanese),
        PartData::OrgChart { .. } => org_chart::sentences(spec, japanese),
        PartData::Code { .. } => code::sentences(spec, japanese),
        _ => Vec::new(),
    }
}

/// The words by which `part_catalog` finds these presets, beyond their names and their use.
pub(super) fn keywords(id: &str) -> &'static [&'static str] {
    match id {
        "gantt-chart/schedule" => &["schedule", "Gantt", "Gantt chart", "project plan", "work plan", "plan with dates", "start and end dates", "progress", "delay", "today line", "スケジュール", "ガントチャート", "線表", "工程表", "日程", "進捗"],
        "flow/milestones" => &["milestones", "timeline", "key dates", "dated events", "history", "launch dates", "マイルストーン", "年表", "沿革", "時系列", "タイムライン", "節目"],
        "matrix/checks" => &["comparison table", "feature comparison", "option comparison", "check marks", "tick", "yes or no", "capabilities", "requirements", "比較表", "機能比較", "選択肢の比較", "対応表", "○×表", "星取表"],
        "matrix/quadrant" => &["quadrant", "2x2", "two by two", "positioning map", "prioritization", "effort and impact", "portfolio", "四象限", "4象限", "二軸", "ポジショニングマップ", "優先順位", "マトリクス図"],
        "matrix/swot" => &["SWOT", "SWOT analysis", "strengths", "weaknesses", "opportunities", "threats", "2x2 text", "SWOT分析", "強み", "弱み", "機会", "脅威", "四つの枠"],
        "contrast/pros-cons" => &["pros and cons", "advantages", "disadvantages", "for and against", "trade-off", "verdict", "メリット", "デメリット", "長所と短所", "利点と欠点", "賛否"],
        "list/checklist" => &["checklist", "to-do list", "status list", "readiness", "open items", "action items", "due date", "チェックリスト", "確認項目", "残作業", "未完了", "進み具合", "担当と期限"],
        "layer/stack" => &["layered architecture", "layers", "stack", "tiers", "platform", "technology stack", "components", "architecture", "レイヤー", "階層構造", "構成図", "アーキテクチャ", "技術スタック", "層"],
        "tree/org-chart" => &["organization chart", "org chart", "organisation chart", "reporting lines", "hierarchy", "team structure", "project organization", "組織図", "体制図", "役割分担", "指揮系統", "プロジェクト体制"],
        "list/code" => &["code", "source code", "code block", "snippet", "terminal", "command line", "shell", "console output", "configuration file", "コード", "ソースコード", "コマンド", "ターミナル", "端末", "設定ファイル"],
        _ => &[],
    }
}

/// The catalog example of a kind: a neutral topic in English, shown under the subtitle "Synthetic example".
pub(super) fn example(kind: &str) -> Option<Value> {
    Some(match kind {
        "schedule" => json!({"kind": kind, "today": "2027-06-25", "tasks": [
            {"label": "Collect requirements", "start": "2027-04-01", "end": "2027-04-30", "group": "Prepare", "status": "done"},
            {"label": "Select the tool", "start": "2027-04-19", "end": "2027-05-21", "group": "Prepare", "status": "done"},
            {"label": "Configure workflows", "start": "2027-05-24", "end": "2027-07-16", "group": "Build", "status": "active", "progress": 0.6},
            {"label": "Move open tickets", "start": "2027-06-07", "end": "2027-07-30", "group": "Build", "status": "late", "progress": 0.2},
            {"label": "Train the teams", "start": "2027-07-19", "end": "2027-08-27", "group": "Build"}
        ], "milestones": [
            {"label": "Tool approved", "date": "2027-05-21"},
            {"label": "Go-live", "date": "2027-09-01"}
        ]}),
        "milestones" => json!({"kind": kind, "events": [
            {"date": "2027-02-15", "label": "Kickoff", "detail": "Scope and budget are agreed."},
            {"date": "2027-04-12", "label": "Pilot starts", "detail": "Two teams use the service daily."},
            {"date": "2027-06-30", "label": "Pilot review", "detail": "Decide whether to extend it.", "emphasis": true},
            {"date": "2027-09-01", "label": "Rollout", "detail": "All regions switch over."},
            {"date": "2027-12-15", "label": "Handover", "detail": "Operations take over support."}
        ]}),
        "checks" => json!({"kind": kind, "corner_label": "Requirement", "columns": [
            {"label": "Keep today's tool"}, {"label": "Extend it"}, {"label": "New service", "highlight": true}
        ], "rows": [
            {"label": "Single sign-on", "cells": ["no", "partial", "yes"]},
            {"label": "Works on mobile devices", "cells": ["no", "partial", "yes"]},
            {"label": "Audit log", "cells": ["partial", "yes", "yes"]},
            {"label": "Keeps existing reports", "cells": ["yes", "yes", "partial"]},
            {"label": "Ready within three months", "cells": ["yes", "no", "yes"]}
        ]}),
        "quadrant" => json!({"kind": kind, "x_axis": {"label": "Effort", "low": "Low", "high": "High"}, "y_axis": {"label": "Benefit", "low": "Low", "high": "High"},
            "quadrants": ["Do first", "Plan", "If time allows", "Leave out"], "highlight": "top_left", "items": [
            {"label": "Reply templates", "x": 0.18, "y": 0.72, "detail": "Shorter answers to common questions.", "emphasis": true},
            {"label": "Self-service page", "x": 0.4, "y": 0.9, "detail": "Fewer tickets for simple requests.", "emphasis": true},
            {"label": "Chat assistant", "x": 0.82, "y": 0.78, "detail": "Needs a clean knowledge base first."},
            {"label": "New form layout", "x": 0.28, "y": 0.26},
            {"label": "Own mobile app", "x": 0.88, "y": 0.2}
        ]}),
        "swot" => json!({"kind": kind, "panels": [
            {"points": ["Service team knows the products", "Short decision paths"]},
            {"points": ["Knowledge sits with a few people", "No support in the evening"]},
            {"points": ["Customers ask for self-service", "Two regions want to join"]},
            {"points": ["Competitors answer around the clock", "Support for the old system ends"]}
        ]}),
        "pros_cons" => json!({"kind": kind, "pros": ["One place for all requests", "Answers can be reused", "Reports without manual work", "Works on mobile devices"],
            "cons": ["Two weeks of training per team", "Old tickets must be moved"], "verdict": "Start with two teams, then decide on the rollout."}),
        "checklist" => json!({"kind": kind, "items": [
            {"label": "Access rights are set up", "status": "done", "owner": "IT", "due": "2027-08-20"},
            {"label": "Teams are trained", "detail": "One session is left.", "owner": "Training", "due": "2027-08-27"},
            {"label": "Open tickets are moved", "detail": "The export of the old system is incomplete.", "status": "blocked", "owner": "Service", "due": "2027-08-28"},
            {"label": "Emergency contact is announced", "owner": "Service", "due": "2027-08-31"}
        ]}),
        "stack" => json!({"kind": kind, "layers": [
            {"label": "Channels", "detail": "Where requests arrive", "items": [{"label": "Portal"}, {"label": "E-mail"}, {"label": "Phone"}]},
            {"label": "Services", "detail": "What handles them", "items": [{"label": "Ticketing"}, {"label": "Knowledge base", "emphasis": true}, {"label": "Reporting"}]},
            {"label": "Data", "detail": "What they share", "items": [{"label": "Customers"}, {"label": "Tickets"}]},
            {"label": "Platform", "detail": "What they run on", "items": [{"label": "Hosting"}, {"label": "Backup"}]}
        ], "side": {"label": "Security", "items": [{"label": "Sign-in"}, {"label": "Audit log"}]}}),
        "org_chart" => json!({"kind": kind, "nodes": [
            {"id": "board", "name": "Steering group", "role": "Final decisions"},
            {"id": "office", "parent": "board", "name": "Project office", "role": "Plan and reports", "assistant": true},
            {"id": "process", "parent": "board", "name": "Process", "role": "Service desk"},
            {"id": "system", "parent": "board", "name": "System", "role": "IT department"},
            {"id": "people", "parent": "board", "name": "People", "role": "Human resources"},
            {"id": "forms", "parent": "process", "name": "Request forms", "role": "Service leads"},
            {"id": "knowledge", "parent": "process", "name": "Knowledge", "role": "Editors"},
            {"id": "setup", "parent": "system", "name": "Configuration", "role": "Vendor and IT"},
            {"id": "data", "parent": "system", "name": "Data migration", "role": "IT operations"},
            {"id": "training", "parent": "people", "name": "Training", "role": "Local trainers"}
        ]}),
        "code" => json!({"kind": kind, "caption": "Check the service before the go-live", "language": "Shell", "style": "terminal",
            "code": "$ service-desk status --region north\nqueue      42 open, 3 blocked\nsync       finished 08:15\nsign-in    ok\n\n$ service-desk check --before-go-live\naccess rights    ok\nopen tickets     3 not moved\nresult           not ready",
            "callouts": [{"line": 2, "text": "Blocked tickets need an owner before the switch."}, {"line": 9, "text": "The check fails until all tickets are moved."}]}),
        _ => return None,
    })
}
