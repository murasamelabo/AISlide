// Changes to a guided input that the MCP server keeps (guidedInputs in mcp.mjs): slides and evidence by id, and the fields around them. An AI
// client writes the arguments of a call in one answer, which has a limit. With these a large deck reaches the server in parts, and a
// correction goes without the rest of the deck.

const MAX_SLIDES = 128;
const MAX_EVIDENCE = 64;

const idsOf = (entries = []) => entries.map(({ id }) => id);
const quoted = (ids) => ids.map((id) => `"${id}"`).join(', ');

function refuseRepeated(name, ids = []) {
  const repeated = ids.find((id, index) => ids.indexOf(id) !== index);
  if (repeated !== undefined) throw new Error(`${name} repeats "${repeated}"`);
}

// The entries of a list without the removed ones and with the replaced ones in their places. `known` says what a replacement of an unknown id is.
function without(entries, removeName, removed = [], replaceName, replaced = []) {
  refuseRepeated(removeName, removed);
  refuseRepeated(replaceName, idsOf(replaced));
  const known = new Set(idsOf(entries));
  const unknown = removed.filter((id) => !known.has(id));
  if (unknown.length) throw new Error(`${removeName} names ${quoted(unknown)}, which the stored input does not have`);
  const both = removed.filter((id) => idsOf(replaced).includes(id));
  if (both.length) throw new Error(`${removeName} and ${replaceName} both name ${quoted(both)}`);
  const replacements = new Map(replaced.map((entry) => [entry.id, entry]));
  return entries.filter(({ id }) => !removed.includes(id)).map((entry) => replacements.get(entry.id) ?? entry);
}

function changedSlides(stored, { replace_slides, add_slides, add_after, remove_slides, slide_order }) {
  const known = new Set(idsOf(stored));
  const unknown = idsOf(replace_slides).filter((id) => !known.has(id));
  if (unknown.length) throw new Error(`replace_slides names ${quoted(unknown)}, which the stored input does not have; add_slides adds new slides`);
  let slides = without(stored, 'remove_slides', remove_slides, 'replace_slides', replace_slides);
  if (add_after !== undefined && !add_slides) throw new Error('add_after says where add_slides go; pass add_slides with it');
  if (add_slides) {
    refuseRepeated('add_slides', idsOf(add_slides));
    const present = idsOf(slides);
    const taken = idsOf(add_slides).filter((id) => present.includes(id));
    if (taken.length) throw new Error(`add_slides names ${quoted(taken)}, which the input already has; replace_slides replaces slides`);
    if (add_after != null && !present.includes(add_after)) throw new Error(`add_after names "${add_after}", which the input does not have`);
    const at = add_after === undefined ? slides.length : present.indexOf(add_after) + 1;
    slides = [...slides.slice(0, at), ...add_slides, ...slides.slice(at)];
  }
  if (slide_order) {
    refuseRepeated('slide_order', slide_order);
    const byId = new Map(slides.map((slide) => [slide.id, slide]));
    const strange = slide_order.filter((id) => !byId.has(id));
    if (strange.length) throw new Error(`slide_order names ${quoted(strange)}, which the input does not have`);
    const missing = idsOf(slides).filter((id) => !slide_order.includes(id));
    if (missing.length) throw new Error(`slide_order leaves out ${quoted(missing)}; it names every slide once, and remove_slides removes slides`);
    slides = slide_order.map((id) => byId.get(id));
  }
  if (!slides.length) throw new Error('The changes leave no slide; a guided input has at least one');
  if (slides.length > MAX_SLIDES) throw new Error(`The changes give ${slides.length} slides; a guided input holds at most ${MAX_SLIDES}`);
  return slides;
}

function changedEvidence(stored, { put_evidence = [], remove_evidence }) {
  const known = new Set(idsOf(stored));
  const evidence = [...without(stored, 'remove_evidence', remove_evidence, 'put_evidence', put_evidence), ...put_evidence.filter(({ id }) => !known.has(id))];
  if (evidence.length > MAX_EVIDENCE) throw new Error(`The changes give ${evidence.length} evidence entries; a guided input holds at most ${MAX_EVIDENCE}`);
  return evidence;
}

// What a call may change, in the order in which it takes effect.
export const guidedChangeNames = ['remove_slides', 'replace_slides', 'add_slides', 'add_after', 'slide_order', 'remove_evidence', 'put_evidence', 'set'];

// The stored input with the changes of a call. The stored one stays as it is, so a refused change and a repeated call leave nothing behind.
export function changedGuidedInput(stored, changes) {
  // Of authoring only the named options change: the others hold choices of an earlier call, and of this server (guidedNotes in icon-names.mjs).
  const { authoring, ...fields } = changes.set ?? {};
  return {
    ...stored, ...fields,
    ...(authoring === undefined ? {} : { authoring: authoring && { ...stored.authoring, ...authoring } }),
    evidence: changedEvidence(stored.evidence, changes),
    slides: changedSlides(stored.slides, changes),
  };
}
