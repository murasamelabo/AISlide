//! Recipes whose page is one native figure over the takeaway: options against criteria, dated events, a process with several owners, peers
//! and the parts of a system. The input of a recipe states the relation; a variant is one figure for it. A field that the chosen figure cannot
//! show is refused with the variant that does, so that nothing that was supplied gets lost.
use crate::{parts::{ArchitectureElement, ArchitectureRelation, CheckColumn, CheckRow, HarveyRow, IconCard, IconRow, MilestoneEvent, PartData, ScheduleMilestone, ScheduleTask, StackLayer, StackPillar, SwimlaneFlow, SwimlaneStep}, recipes::{ReaderGoal, RecipeData, RecipeRelationship}, Error, Result};
use serde_json::{json, Value};

/// A figure of a recipe: the recipe, the preset that draws it, and its data.
type Figure = (&'static str, &'static str, PartData);

/// Most steps, elements or tasks of a page that a recipe builds; a longer list belongs on several pages.
const MOST: usize = 12;

/// Refuses a field that the variant would leave out.
fn absent(given: bool, field: impl std::fmt::Display, variant: &str, instead: &str) -> Result<()> {
    if given { return Err(Error::Invalid(format!("recipe {field}: {variant} does not show it; {instead}"))); }
    Ok(())
}

fn unknown(recipe: &str, variants: &str) -> Error { Error::Invalid(format!("{recipe} requires {variants}")) }

/// The figure of a recipe of this module; `None` for the data of the other recipes.
pub(crate) fn figure(data: &RecipeData, variant: &str) -> Result<Option<Figure>> {
    Ok(Some(match data {
        RecipeData::OptionComparison { criterion_heading, options, criteria, scale } => comparison(variant, criterion_heading, options, criteria, scale)?,
        RecipeData::MilestonePlan { events, tasks, today } => plan(variant, events, tasks, today)?,
        RecipeData::ProcessHandoff { lanes, steps, flows } => handoff(variant, lanes, steps, flows)?,
        RecipeData::PeerConcepts { peers } => concepts(variant, peers)?,
        RecipeData::ArchitectureOverview { layers, side, system, elements, relations } => architecture(variant, layers, side, system, elements, relations)?,
        _ => return Ok(None),
    }))
}

fn comparison(variant: &str, heading: &str, options: &[CheckColumn], criteria: &[CheckRow], scale: &[String]) -> Result<Figure> {
    match variant {
        "check-matrix" => {
            absent(!scale.is_empty(), "scale", variant, "use rated-matrix for levels on a scale")?;
            Ok(("option-comparison", "matrix/checks", PartData::Checks {
                columns: options.to_vec(), rows: criteria.to_vec(), corner_label: heading.into(), legend: None, note: String::new(), words: None,
            }))
        }
        "rated-matrix" => {
            if scale.len() != 5 { return Err(Error::Invalid(format!("recipe scale has {} words; rated-matrix requires five, from level 0 to level 4", scale.len()))); }
            absent(!heading.is_empty(), "criterion_heading", variant, "leave it out")?;
            // The options are the rows of this figure.
            let rows = options.iter().enumerate().map(|(option, entry)| {
                absent(entry.highlight, format_args!("options/{option}/highlight"), variant, "name the recommended option in takeaway, or use check-matrix")?;
                let levels = criteria.iter().enumerate().map(|(row, criterion)| {
                    let cell = criterion.cells.get(option).ok_or_else(|| Error::Invalid(format!("recipe criteria/{row}/cells has {} of {} entries, one for each option", criterion.cells.len(), options.len())))?;
                    cell.trim().parse::<u8>().ok().filter(|level| *level <= 4)
                        .ok_or_else(|| Error::Invalid(format!("recipe criteria/{row}/cells/{option} is {cell:?}; rated-matrix takes levels from 0 to 4, check-matrix takes yes, partial, no, na or a short fact")))
                }).collect::<Result<_>>()?;
                Ok(HarveyRow { label: entry.label.clone(), levels })
            }).collect::<Result<_>>()?;
            Ok(("option-comparison", "matrix/harvey-balls", PartData::HarveyMatrix {
                columns: criteria.iter().map(|criterion| criterion.label.clone()).collect(), rows, legend: scale.to_vec(), message: None,
            }))
        }
        _ => Err(unknown("option-comparison", "check-matrix or rated-matrix")),
    }
}

fn plan(variant: &str, events: &[MilestoneEvent], tasks: &[ScheduleTask], today: &str) -> Result<Figure> {
    match variant {
        "milestone-axis" => {
            absent(!tasks.is_empty(), "tasks", variant, "use dated-schedule for work with a first and a last day")?;
            absent(!today.is_empty(), "today", variant, "use dated-schedule")?;
            Ok(("milestone-plan", "flow/milestones", PartData::Milestones { events: events.to_vec(), spacing: Default::default() }))
        }
        "dated-schedule" => {
            if tasks.is_empty() { return Err(Error::Invalid("recipe tasks is empty; dated-schedule requires 1-10 tasks with a first and a last day, milestone-axis takes events alone".into())); }
            let milestones = events.iter().enumerate().map(|(index, event)| {
                absent(!event.detail.is_empty(), format_args!("events/{index}/detail"), variant, "leave it out, or use milestone-axis")?;
                absent(event.emphasis, format_args!("events/{index}/emphasis"), variant, "leave it out, or use milestone-axis")?;
                Ok(ScheduleMilestone { label: event.label.clone(), date: event.date.clone(), task: String::new() })
            }).collect::<Result<_>>()?;
            Ok(("milestone-plan", "gantt-chart/schedule", PartData::Schedule {
                start: String::new(), end: String::new(), scale: None, today: today.into(), tasks: tasks.to_vec(), milestones, legend: None, words: None,
            }))
        }
        _ => Err(unknown("milestone-plan", "milestone-axis or dated-schedule")),
    }
}

fn handoff(variant: &str, lanes: &[String], steps: &[SwimlaneStep], flows: &[SwimlaneFlow]) -> Result<Figure> {
    if variant != "swimlane" { return Err(unknown("process-handoff", "swimlane")); }
    if !(2..=MOST).contains(&steps.len()) { return Err(Error::Limit(format!("recipe steps has {} entries; process-handoff requires 2-{MOST}, split a longer process", steps.len()))); }
    if steps.iter().all(|step| step.lane == steps[0].lane) {
        return Err(Error::Invalid("recipe steps are all in one lane; process-handoff needs a handoff between two, use flow/open-steps or vertical-flow/rail for the steps of one owner".into()));
    }
    // Without flows the order of the steps is the process.
    let flows = if flows.is_empty() {
        steps.windows(2).map(|pair| SwimlaneFlow { from: pair[0].id.clone(), to: pair[1].id.clone(), label: String::new(), exception: false }).collect()
    } else { flows.to_vec() };
    Ok(("process-handoff", "flow/swimlane", PartData::Swimlane { lanes: lanes.to_vec(), steps: steps.to_vec(), flows }))
}

fn concepts(variant: &str, peers: &[IconCard]) -> Result<Figure> {
    match variant {
        "icon-rows" => {
            let rows = peers.iter().enumerate().map(|(index, peer)| {
                for (given, field) in [(!peer.caption.is_empty(), "caption"), (!peer.points.is_empty(), "points"), (!peer.tag.is_empty(), "tag")] {
                    absent(given, format_args!("peers/{index}/{field}"), variant, "use icon-cards for several attributes")?;
                }
                Ok(IconRow { label: peer.label.clone(), detail: peer.detail.clone(), detail_emphasis: Vec::new(), icon: peer.icon.clone(), accent: peer.accent.clone(), id: String::new() })
            }).collect::<Result<_>>()?;
            // A few short peers leave each row the height for larger text.
            let body_size = (peers.len() <= 4 && peers.iter().all(|peer| peer.detail.chars().count() <= 80)).then_some(18.0);
            Ok(("peer-concepts", "list/icon-rows", PartData::IconRows { rows, boxed: false, body_size, message: None }))
        }
        "icon-cards" => Ok(("peer-concepts", "list-horizontal/icon-cards", PartData::IconCards { cards: peers.to_vec(), columns: None, numbered: false, body_size: None, message: None })),
        _ => Err(unknown("peer-concepts", "icon-rows or icon-cards")),
    }
}

fn architecture(variant: &str, layers: &[StackLayer], side: &Option<StackPillar>, system: &str, elements: &[ArchitectureElement], relations: &[ArchitectureRelation]) -> Result<Figure> {
    match variant {
        "layered-stack" => {
            for (given, field) in [(!system.is_empty(), "system"), (!elements.is_empty(), "elements"), (!relations.is_empty(), "relations")] {
                absent(given, field, variant, "use container-diagram for named elements and their relations")?;
            }
            Ok(("architecture-overview", "layer/stack", PartData::Stack { layers: layers.to_vec(), side: side.clone() }))
        }
        "container-diagram" => {
            absent(!layers.is_empty(), "layers", variant, "use layered-stack")?;
            absent(side.is_some(), "side", variant, "use layered-stack")?;
            Ok(("architecture-overview", "correlation/c4-container", PartData::Architecture { system: system.into(), elements: elements.to_vec(), relations: relations.to_vec() }))
        }
        _ => Err(unknown("architecture-overview", "layered-stack or container-diagram")),
    }
}

/// The recipe for a relationship and the most items that one page of it holds.
pub(crate) fn for_relationship(relationship: RecipeRelationship) -> Option<(&'static str, usize)> {
    Some(match relationship {
        RecipeRelationship::Comparison => ("option-comparison", 8),
        RecipeRelationship::Milestones => ("milestone-plan", 10),
        RecipeRelationship::Sequence => ("process-handoff", MOST),
        RecipeRelationship::Peers => ("peer-concepts", 6),
        RecipeRelationship::Architecture => ("architecture-overview", MOST),
        _ => return None,
    })
}

/// The variant to name first for what the reader wants to do with the page.
pub(crate) fn first_choice(relationship: RecipeRelationship, goal: Option<ReaderGoal>) -> Option<&'static str> {
    match (relationship, goal?) {
        (RecipeRelationship::Milestones, ReaderGoal::PlanActions) => Some("dated-schedule"),
        (RecipeRelationship::Architecture, ReaderGoal::TraceFlow) => Some("container-diagram"),
        _ => None,
    }
}

/// The entries of the recipe catalog. `items_max` is the capacity of a variant that holds less than the recipe, `limits` has the other limits in
/// which it takes less, and `requires` what it needs beyond the fields of the recipe.
pub(crate) fn catalog() -> Vec<Value> {
    let Value::Array(entries) = json!([
        {
            "id": "option-comparison", "relationship": "comparison",
            "use_when": "Two or more options are judged by the same supplied criteria and the page states a decision or a recommendation.",
            "avoid_when": "Explanations of two alternatives without shared criteria (contrast/panels), arguments for and against one proposal (contrast/pros-cons), measured numbers (a table, matrix/heatmap or a chart), or a rating that nobody made.",
            "required": ["title", "source_caption", "takeaway", "options", "criteria"],
            "limits": {"items_min": 2, "items_max": 8, "criteria_max": 8, "label_chars": 24, "criterion_chars": 48, "cell_chars": 12},
            "variants": [
                {"id": "check-matrix", "pattern": "focus/full", "part": "matrix/checks", "items_max": 5, "reason": "Up to five options side by side with a mark or a short fact for each of up to eight criteria; highlight tints the recommended option.", "fallback": "rated-matrix"},
                {"id": "rated-matrix", "pattern": "focus/full", "part": "matrix/harvey-balls", "limits": {"criteria_max": 6, "criterion_chars": 24}, "requires": ["scale"], "reason": "Up to eight options rated from 0 to 4 on two to six criteria with labels of at most 24 characters; the five words of the supplied scale stay visible.", "fallback": "split-content"}
            ]
        },
        {
            "id": "milestone-plan", "relationship": "milestones",
            "use_when": "Supplied dates or periods mark what has to be reached, with or without the work that leads there.",
            "avoid_when": "Phases without dates (flow/roadmap), steps of a procedure, or dates that are not agreed yet; do not invent one.",
            "required": ["title", "source_caption", "takeaway", "events"],
            "limits": {"items_min": 2, "items_max": 10, "label_chars": 40, "detail_chars": 100},
            "variants": [
                {"id": "milestone-axis", "pattern": "focus/full", "part": "flow/milestones", "items_max": 8, "reason": "Two to eight events on one axis with their dates and a short explanation; one of them can carry the message.", "fallback": "split-content"},
                {"id": "dated-schedule", "pattern": "focus/full", "part": "gantt-chart/schedule", "limits": {"events_max": 6, "label_chars": 24}, "requires": ["tasks"], "reason": "Up to ten tasks as bars from their first to their last day with up to six events above them, and the line of today where it is supplied. Dates are YYYY-MM-DD.", "fallback": "milestone-axis"}
            ]
        },
        {
            "id": "process-handoff", "relationship": "sequence",
            "use_when": "An ordered process passes between two to five roles or systems, and the reader has to see who acts and where it changes hands.",
            "avoid_when": "Steps of a single owner (flow/open-steps for short actions, vertical-flow/rail for longer explanations), messages between participants in time (flow/sequence), or more than seven columns.",
            "required": ["title", "source_caption", "takeaway", "lanes", "steps"],
            "limits": {"items_min": 2, "items_max": MOST, "lanes_max": 5, "label_chars": 40},
            "variants": [{"id": "swimlane", "pattern": "focus/full", "part": "flow/swimlane", "reason": "Each role has a lane, so every arrow between lanes is a handoff. Without flows the steps follow in the supplied order.", "fallback": "split-content"}]
        },
        {
            "id": "peer-concepts", "relationship": "peers",
            "use_when": "Two to six concepts of equal rank stand beside each other, each with a heading and a short explanation.",
            "avoid_when": "Steps, ranks, alternatives to choose from or measured values; equal containers would hide that relation.",
            "required": ["title", "source_caption", "takeaway", "peers"],
            "limits": {"items_min": 2, "items_max": 6, "label_chars": 48, "detail_chars": 200},
            "variants": [
                {"id": "icon-rows", "pattern": "focus/full", "part": "list/icon-rows", "reason": "Each peer has the full width for its heading and explanation, with hairlines instead of boxes; the page stays filled with three as with six.", "fallback": "icon-cards"},
                {"id": "icon-cards", "pattern": "focus/full", "part": "list-horizontal/icon-cards", "reason": "Up to six peers that each carry several attributes: a caption, points or a tag besides the explanation.", "fallback": "split-content"}
            ]
        },
        {
            "id": "architecture-overview", "relationship": "architecture",
            "use_when": "The reader needs the parts of one system and where they belong: its layers with their components, or its containers and what they exchange.",
            "avoid_when": "Networks, deployments and any structure that is neither layered nor one system boundary; use diagram/custom with supplied subjects, boundaries and labeled relations.",
            "required": ["title", "source_caption", "takeaway"],
            "limits": {"items_min": 2, "items_max": MOST, "label_chars": 24, "relation_chars": 24},
            "variants": [
                {"id": "layered-stack", "pattern": "focus/full", "part": "layer/stack", "items_max": 6, "requires": ["layers"], "reason": "Two to six layers from the top with their components, and a pillar for what cuts across all of them.", "fallback": "container-diagram"},
                {"id": "container-diagram", "pattern": "focus/full", "part": "correlation/c4-container", "requires": ["system", "elements", "relations"], "reason": "One system boundary with containers and databases, the people and systems around it, and labeled relations.", "fallback": "split-content"}
            ]
        }
    ]) else { return Vec::new() };
    entries
}
