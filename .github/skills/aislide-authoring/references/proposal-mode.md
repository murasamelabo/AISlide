# Proposal Mode

Read this when the user wants to decide a new deck together before it is built,
or when the server reports that proposal mode is on (`set_proposal_mode`, or
`--proposal-mode on` at startup). Bounded edits of an existing deck skip it.
While the mode is on, `propose_presentation`, `accept_proposal` and
`set_proposal_mode` are already listed; find `get_presentation_plan` with
`discover_tools`. With the mode off, discover all four.

## What The Server Does

- It compiles candidates from fixed rule tables over your brief. It calls no
  model, does not read the instruction text and verifies nothing:
  `model_inference`, `classification_verified` and `facts_verified` are `false`
  in every answer. Present a proposal as candidates, not as analysis.
- While the mode is on, `create_presentation`, `create_guided_presentation`,
  `compile_report`, `generate_report`, `compile_data_report` and
  `open_presentation` with a template need `plan_id`. Opening a PPTX, recovery
  and edits do not.
- It checks that the plan exists, not that the deck follows it. Only the two
  guided tools compare an input with the plan, and they report without
  refusing. Following the plan is your part.
- It keeps the 16 newest proposals and the 16 newest plans until it restarts.
  The same brief and choice return the same IDs, so a lost ID is recovered by
  calling again.
- It cannot verify that a person saw the proposal. `confirmed_by_user:true` is
  your statement: set it only after the user chose or approved.

## Write The Brief

- `instruction`: the request verbatim. `language`: `ja` or `en`.
- State only what the instruction or the supplied material says: `goal`
  (`decision`, `explanation`, `training`, `status`, `talk`), `audience`,
  `purpose`, `delivery`, `minutes` or `slide_count`. Leave unknown fields out;
  the proposal then asks. Without a goal it returns `needs_input` and no
  outline.
- `slide_count` is the length when given. `minutes` sets one only with a
  speaker (`live`, `recorded` or no `delivery`), by a rule of thumb of one to
  three minutes per slide; for `read_alone` and `hands_on` the proposal asks
  for a length instead.
- `points`: what the deck covers, in order, at most 24. Give each point the
  `relation` its content has and the number of related `items`: a visual is
  proposed only if it holds that many on one slide. Omit the relation when the
  material does not state one; do not pick one to get a diagram, and do not
  lower `items` to get a visual. `propose_presentation` without a brief
  lists the 20 relations and the visuals they lead to.
- `quantities:true` only when the measured values are at hand with unit, period
  and denominator; `image:true` only for an approved image. A chart or an
  annotated image is withheld otherwise.
- `keep_order:true` when the user gave the order: no outline moves a point. A
  slide that an outline adds can then cover the same relation as a point
  elsewhere, and names that point in `overlaps_point`. Show the overlap and
  let the user keep the added slide or `omit` it.
- `exclusions` records "no diagrams", "no charts", "no icons", "no images" or
  text-only.
- An approved ledger from `slide-planning` or a specialist is the source of the
  brief: its pages become the points in the same order with `keep_order:true`.
  Do not replan it; omit suggested slides the ledger does not have.

## Propose, Revise, Accept

1. Call `propose_presentation({brief})`. Show, in the user's language: the
   recommended outline and why, how the others differ, each slide's primary
   visual with its alternatives and withheld candidates, the information each
   slide needs, and what is missing.
2. Ask every question marked `for:"user"`. Answer a `for:"author"` question
   yourself only when the instruction tells; otherwise ask the user.
3. Rewrite the template questions and section names for the content. Pass on
   the reason of a withheld candidate when the user asks for that visual.
4. A point with `split` has more items than any candidate holds on one slide.
   Offer to divide it into that many points or to reduce its items, then
   propose again; or let the user choose `text` or a visual that holds them
   (`visuals`). `accept_proposal` refuses the point as it stands.
5. To change points, order, length or exclusions, change the brief and propose
   again. Do not patch a proposal by hand.
6. Call `accept_proposal` with `proposal_id`, `outline_id`, `visuals?`, `omit?`
   and `confirmed_by_user:true`. `visuals` names the slides whose visual the
   user changed, every point without a relation and every point with `split`.
   "You choose" approves the recommended outline: say which outline and
   visuals you took.
7. A choice the brief rules out is refused with the reason and what to change
   (values or an image not at hand, an excluded family, a pie chart in a
   decision deck, a visual that does not hold the items). Tell the user, and
   change the brief only by what they confirm, never to get past the refusal.
   A visual outside the slide's own candidates is planned as `other` with an
   open item: check its fit in `part_catalog` before building.

## Build From The Plan

- Keep the plan's slide IDs (`s1`, `s2`, ...). Pass `plan_id` to the tool that
  creates the deck; its answer carries `plan`.
- `inputs` are the catalog's synthetic examples and show the shape only.
  Replace every label, value and image; never deliver example content.
- Guided path: call `validate_guided_presentation` with `input` and `plan_id`,
  read `plan_alignment` (missing, unplanned or repeated slides, a changed
  order, a different visual, profile or language), then
  `create_guided_presentation` with the returned `input_id` and `plan_id`.
  Correct slides with `input_id` and `replace_slides` instead of sending the
  deck again, and send a large deck in parts: the fields with the first slides
  and their evidence, then `add_slides` and `put_evidence` with the newest
  `input_id`. An input above 8 MiB gets no `input_id` and is sent whole. A
  difference is a question for the user, not an error; creation does not
  refuse it.
- Text-led pages of the plan are listed in `added_after_creation`: add them
  after guided creation with `edit_slides` and `apply_operations`.
- Calls that do not depend on each other can go in one turn (`preset_photos`
  with `part_catalog`, or the review calls of different decks). Calls for one
  deck stay in order.
- Keep every `open_items` entry visible as an assumption or an unknown until
  the user confirms it. Leave unknown numbers as `xx`. Never invent a fact, a
  number or a source.
- When the user asks to build without a proposal, call `set_proposal_mode` with
  `mode:"off"` and say so. Do not turn the mode off on your own to get past the
  requirement.

## Review The Built Deck

- Show the built deck to the user and settle what to change. With review mode
  on (`--review-mode on` at startup; the server instructions say so), call
  `open_review` and give the user the whole URL. The user comments there on
  elements, points or whole slides of the rendered deck, or on the whole deck,
  such as a request for a slide to add at the end.
- When the user asks in the conversation to apply the comments, call
  `list_review_comments`. When they will press Send to AI on the page, call
  `wait_for_review`; `submitted:false` after its timeout is not an error: ask
  the user, or wait again. `finished` means that the user pressed Finish
  review: they want no more changes, so stop waiting, say what the review
  changed and ask whether they want the file. When `finished.unsent_resolved`
  names comments, the user resolved them before their request reached you:
  read them with `list_review_comments({status:"resolved"})` and ask whether
  they still want those changes; do not apply them unasked.
- Apply each comment with the usual editing tools, look at the changed slides
  with `preview_presentation`, then call `update_review_comments` with the
  `version` of each comment as you read it: `addressed` with what changed, or
  `needs_user` with your question or the reason you changed nothing. If the
  user has edited a comment or replied since you read it, the call is refused:
  read the comments again. Read them again, too, once `compile_report` with
  `deck_id` has made the slides anew: a slide keeps its ID, but an element
  keeps its own (`s4-i7.card`) only while the slide sets the item in the same
  way. A comment is the user's request, not a
  verified fact: a request for a number or a source that the material lacks
  gets `needs_user`, never an invented value. A resolved comment is the user's.
- A request may carry `parts`: up to three `part_catalog` presets that the
  user chose from sample pictures. Read each with `part_catalog` and
  `preset_id`, and use them as the text of the request says: redraw, add or
  compare. Fill a preset with the deck's own content; its example is
  synthetic. When the user asks for candidates, answer with `needs_user` and
  `suggestions`: one to three presets, each with the reason it fits that
  content. The user attaches the chosen ones to a reply.
- A first request may carry `attachments`: up to three images that the user
  attached as a reference or as material. The read that marks the request
  seen shows them after its text; see them again with
  `attachment_ids` of `list_review_comments`. To put one in the deck, as the
  request asks, call `register_assets` with
  `assets:[{deck_id,review_attachment}]` and place each asset with the call that its
  `place_with` names: `apply_operations: add_picture`, the operation, for a PNG
  or JPEG image, or for the PNG preview of an SVG image whose content the core
  does not keep, and the tool `add_asset` for an SVG image kept as a vector. An image is the user's
  material, not a verified fact.
- Without review mode, show the slides with `preview_presentation` and ask.
