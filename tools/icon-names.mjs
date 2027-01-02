// Icons by name. Where a part or a graph takes an icon, and in add_picture, an AI client may write {"name":"shield-check"} instead of a picture or a
// handle. The MCP server finds the icon in the installed Lucide library and draws it in a color of the deck, or takes the cloud icon that has this
// id, and puts the picture in its place before the request goes to the core: the core and the document hold pictures, never names. The handle of an
// SVG in an icon field is drawn as well.
import { randomUUID } from 'node:crypto';
import { z } from 'zod';
import { contrastRatio, defaultThemeColors, slideDesign } from '../packages/client/index.mjs';
import { lucideNameFinder, nearLucideNames } from './lucide-search.mjs';

// Drawn icons that a process keeps, about 6 KB each as base64.
const MAX_DRAWN_ICONS = 256;
const STROKE_WIDTH = 1.8;
// The contrast that WCAG 2 asks of graphics is 3. The rest is for rounding: a pale disc can be drawn a step lighter or darker than it is mixed here.
const READABLE = 3.05;

const channels = (color) => [0, 2, 4].map((at) => parseInt(color.slice(at, at + 2), 16));
const rgb = (values) => values.map((value) => Math.round(value).toString(16).padStart(2, '0')).join('').toUpperCase();
const mix = (color, surface, share) => { const below = channels(surface); return rgb(channels(color).map((channel, index) => channel + (below[index] - channel) * share)); };
const tint = (color, white) => mix(color, 'FFFFFF', white);
const painted = (color, colors) => color.startsWith('@') ? colors[color.slice(1)] : color;

// The theme of a guided deck: its brand color and tints of it (crates/aislide-core/src/guided.rs).
export function guidedThemeColors(brandColor) {
  const primary = (brandColor ?? '1976D2').toUpperCase();
  return { ...defaultThemeColors, dk1: '222222', dk2: '5F6F78', lt2: 'EEF3F6', accent1: primary, accent2: tint(primary, 0.28), accent3: tint(primary, 0.52), accent4: tint(primary, 0.75), accent5: primary, accent6: '222222' };
}

// The colors of the left and the right panel of contrast/panels that name none (crates/aislide-core/src/parts/boxes/panels.rs).
const panelAccents = ['@dk2', '@accent1'];

// The color of an icon that names none: one that its surroundings have already, if it stands out from what the core draws behind the icon.
// In a graph that is the fill of the node or the group; the icons of rows, columns and steps sit on a disc in a pale tint of their accent, those
// of layers on one in the color of the page, and on icon cards, in panels and on the cards and metrics of compose_slide and compile_report 14 %
// of the accent cover the surface of the card: @lt2, or @lt1 in designs with framed or open cards, and for the right one of two panels also 15 %
// of its accent on @lt1. A picture keeps its color when the deck gets another design, so the icon has to stand out on each of these surfaces. If
// no color does, because one is light and another dark, the first one decides, which is that of a deck without a preset.
// The last candidate, an accent, is darkened by up to half when it is too pale, or lightened on a theme with a dark page, so that the icon keeps
// the hue of the brand color. If that does not help either, as on a fill in the accent itself, the icon is as dark or as light as the text of the
// theme.
function defaultColor(path, around, { colors, background, groups }) {
  const paint = (color) => painted(color, colors);
  // A tint is mixed with white, or with the page where that is darker than the words on it (mix in crates/aislide-core/src/parts/briefing.rs).
  const night = contrastRatio(colors.lt1, '000000') < contrastRatio(colors.dk1, '000000');
  const pale = (color, share) => mix(paint(color), night ? colors.lt1 : 'FFFFFF', share);
  const site = path.findLast((step) => typeof step === 'string' && step !== 'icon');
  const owner = around.at(-1);
  const holder = around.at(-2);
  let grounds;
  let candidates;
  if (owner.op === 'add_picture') {
    grounds = [background];
    candidates = ['@accent1'];
  } else if (site === 'nodes' || site === 'node') {
    const behindNode = owner.group ? (groups ?? holder.groups)?.find(({ id }) => id === owner.group)?.fill ?? '@lt2' : background;
    grounds = [owner.presentation === 'icon' ? behindNode : owner.fill ?? '@lt1'];
    candidates = [owner.color === '@dk1' ? undefined : owner.color, owner.stroke, '@accent1'];
  } else if (site === 'groups' || site === 'group') {
    grounds = [owner.fill ?? '@lt2'];
    candidates = [owner.header_color === '@dk1' ? undefined : owner.header_color, owner.stroke === '@dk2' ? undefined : owner.stroke, '@accent1'];
  } else {
    const panel = path.at(-5) === 'panels' ? path.at(-4) : undefined;
    const accent = around.findLast((object) => object.accent)?.accent ?? panelAccents[panel] ?? '@accent1';
    const veiled = panel !== undefined || owner.kind === 'metric' || ['cards', 'icon_cards'].includes(holder.kind) || typeof holder.layout === 'string'
      || holder.kind === 'peer_concepts' && around[0].variant === 'icon-cards';
    const surfaces = panel !== undefined && holder.fill ? [paint(holder.fill)] : [...(panel === 1 ? [mix(paint(accent), colors.lt1, 0.85)] : []), colors.lt2, colors.lt1];
    grounds = holder.icon_fill ? [holder.icon_fill] : path.at(-3) === 'layers' ? ['@lt1'] : veiled ? surfaces.map((surface) => mix(paint(accent), surface, 0.86)) : [pale(accent, 0.88)];
    candidates = [accent];
  }
  const inks = candidates.filter(Boolean).map(paint);
  const shades = [0.1, 0.2, 0.3, 0.4, 0.5].map((share) => mix(inks.at(-1), night ? 'FFFFFF' : '000000', share));
  const least = (color, behind) => Math.min(...behind.map((ground) => contrastRatio(color, paint(ground))));
  const choose = (behind) => [...inks, ...shades].find((color) => least(color, behind) >= READABLE) ?? (least(colors.dk1, behind) >= least(colors.lt1, behind) ? colors.dk1 : colors.lt1);
  const color = choose(grounds);
  return least(color, grounds) >= READABLE ? color : choose(grounds.slice(0, 1));
}

// Whether an icon stands on the page itself: one that is a picture of its own, or that of a node without a card, outside of all groups.
const onPage = ({ op, presentation, group }) => op === 'add_picture' || presentation === 'icon' && !group;

// What a call does to its slides, in this order. A recipe composes its slide with a pattern, and a report all of its slides, which are new.
const operationsOf = (tool, input) => input.operations ?? (tool === 'compile_report' || tool.endsWith('_recipe') ? [{ op: 'compose_slide', slide_id: input.slide_id, spec: { pattern: {} } }] : []);
const composesPattern = ({ op, spec }) => op === 'compose_slide' && Boolean(spec.pattern);

// Whether a deck has the plain design, not a preset or somebody's template. is_plain in design_presets.rs looks at the
// placeholders of the layouts as well.
const isPlain = (design) => !design || design.masters.length === 1 && design.masters[0].id === 'master-1' && design.masters[0].background === '@lt1'
  && ['blank', 'title-content', 'two-columns', 'section'].every((id) => design.layouts.some((layout) => layout.id === id));

// A slide as the operations of a call leave it, as far as its colors go. compose_slide with blocks takes it off its layout. With a pattern it
// goes to the layout that the design tokens name; there it shows the page of a preset, and otherwise keeps a page color of its own, unless that
// is the one of a section slide in the plain design (place in composition_pattern.rs). Without the graphics of a master its texts have to be
// readable on the page.
function slideAfter(slide, operations, design, tokens) {
  return operations.filter(({ slide_id }) => slide_id === slide.id).reduce((before, operation) => {
    if (operation.op === 'set_slide_background') return { ...before, background: operation.color, inherit_background: false };
    if (operation.op !== 'compose_slide') return before;
    if (!composesPattern(operation)) return readable({ ...before, layout_id: undefined }, design);
    const after = { ...before, layout_id: tokens?.layout_id ?? before.layout_id, inherit_background: before.inherit_background || tokens?.master_graphics,
      background: before.background === '@accent1' && isPlain(design) ? '@lt1' : before.background };
    return tokens?.master_graphics ? after : readable(after, design);
  }, slide);
}

// The theme colors of a slide and the background it shows.
function slideColors(design, slide) {
  const { theme, background = '@lt1' } = slideDesign(design, slide);
  return { colors: { ...defaultThemeColors, ...theme?.colors }, background };
}

// The slide with the light page of its theme, if its texts are easier to read there than on the background that it has (readable_page in
// crates/aislide-core/src/composition.rs).
function readable(slide, design) {
  const { colors, background } = slideColors(design, slide);
  const contrast = (ground) => Math.min(...[colors.dk1, colors.dk2].map((ink) => contrastRatio(ink, painted(ground, colors))));
  return contrast(background) < 4.5 && contrast(background) < contrast('@lt1') ? { ...slide, background: '@lt1', inherit_background: false } : slide;
}

const PICTURE_ONLY = 'This field takes a picture (base64 with mime_type, or the asset_id of a registered PNG or JPEG), not an icon by name: that goes in an icon field, or in icon of the operation add_picture';
// The error option of a schema that takes a picture and has no field `name`: a name in it is answered with what the field takes.
export const pictureOnly = { error: (issue) => issue.code === 'unrecognized_keys' && issue.keys.includes('name') ? PICTURE_ONLY : undefined };

// A cloud icon is named by its id, such as aws/category/analytics; no Lucide name has a slash.
const isCloud = (name) => name.includes('/');
const iconName = z.string().min(1).max(128).describe('Lucide icon by name, such as shield-check, drawn in color, by default the accent or node color around it; or an Azure, AWS or GCP icon by its id, in its own colors (find_icons lists both). Decorative unless alt is given. One icon per concept through the deck, none for a number or a date.');
const strokeWidth = z.number().min(1).max(3);
const iconForms = [{ required: ['name'] }, { required: ['asset_id'], not: { required: ['base64'] } }, { required: ['base64', 'mime_type'], not: { required: ['asset_id'] } }];
const ownColors = [(value) => !(value.name && isCloud(value.name)) || value.color === undefined && value.stroke_width === undefined, 'A cloud icon keeps its own colors: leave out color and stroke_width'];
const pictureField = { description: 'A prepared picture, not an icon by name', not: { required: ['name'] } };

// The icon of parts and graphs, and the picture of the fields named image. A picture is an icon without the name, so that the published schema
// of a tool holds the fields once.
export function iconSchemas({ base64, mime_type, alt, decorative, asset_id, color }) {
  const graphIcon = z.object({ name: iconName.optional(), color: color.optional(), stroke_width: strokeWidth.optional(), alt: alt.optional(), decorative: decorative.optional(), asset_id: asset_id.optional(), base64: base64.optional(), mime_type: mime_type.optional() }).strict()
    .refine((value) => [value.name, value.asset_id, value.base64].filter((given) => given !== undefined).length === 1
      && (value.base64 === undefined || value.mime_type !== undefined), 'Supply one of name (of an icon), asset_id, or base64 with mime_type')
    .refine(...ownColors)
    .refine((value) => value.name === undefined ? value.color === undefined && value.stroke_width === undefined : value.mime_type === undefined, 'color and stroke_width belong to an icon by name, mime_type to a prepared picture, which keeps its own colors')
    .meta({ oneOf: iconForms });
  // The icon that is a picture of its own, in add_picture, which has the alternative text.
  const namedIcon = z.object({ name: iconName, color: color.optional(), stroke_width: strokeWidth.optional() }).strict().refine(...ownColors);
  // register adds the published text to the schema itself. meta would make one more schema of it, and zod would publish all fields again.
  return { namedIcon, graphIcon, graphPicture: graphIcon.refine((value) => value.name === undefined, PICTURE_ONLY).register(z.globalRegistry, pictureField) };
}

// The same for the catalogs of the core, which know neither handles nor names. catalogIcon adds the name to the picture that this server
// publishes for their GraphIcon. catalogPicture marks a field named image, which refuses a name.
export function catalogIcon(picture, color) {
  const published = (schema) => { const { $schema: _dialect, ...rest } = z.toJSONSchema(schema); return rest; };
  return { ...picture, description: `An icon by name, {name, color?, stroke_width?, alt?, decorative?}, which this server draws. Or a prepared picture. ${picture.description}`,
    properties: { name: published(iconName), color: published(color), stroke_width: published(strokeWidth), ...picture.properties }, oneOf: iconForms };
}
export function catalogPicture({ image }) {
  for (const field of [image, ...(image?.anyOf ?? [])]) if (field?.$ref?.endsWith('/GraphIcon')) Object.assign(field, pictureField);
}

// A client copies the example that part_catalog shows it. The core's examples of the presets that take icons have none, since the core knows
// no names. The rows of the two panels are pairs, so both panels show the same icons.
const exampleIcons = {
  'list-horizontal/icon-cards': ['layers', 'shield-check', 'bot'],
  'list/icon-rows': ['radar', 'zap', 'users-round'],
  'list-horizontal/icon-columns': ['scan-search', 'fingerprint-pattern', 'life-buoy'],
  'flow/cards': ['blocks', 'workflow', 'network'],
  'contrast/panels': ['radio', 'layers', 'zap', 'user-round-check'],
};
export function withExampleIcons(catalog) {
  const give = (items, names) => items.map((item, index) => names[index] ? { ...item, icon: { name: names[index] } } : item);
  return { ...catalog, presets: catalog.presets.map((preset) => {
    const names = exampleIcons[preset.id];
    if (!names || !preset.example?.data) return preset;
    const data = Object.fromEntries(Object.entries(preset.example.data).map(([key, value]) => [key,
      key === 'panels' ? value.map((panel) => ({ ...panel, items: give(panel.items, names) }))
        : ['cards', 'rows', 'steps', 'items'].includes(key) ? give(value, names) : value]));
    return { ...preset, example: { ...preset.example, data } };
  }) };
}

const iconLabel = (name) => `${name.replace(/([a-z0-9])([A-Z])/g, '$1 $2')} icon`;

// The drawing of an icon, for create_graph_icon of the core.
function iconSvg({ createElement, render }, component, color, stroke_width = STROKE_WIDTH) {
  const svg = render(createElement(component, { size: 96, color: `#${color}`, strokeWidth: stroke_width }));
  return { base64: Buffer.from(svg).toString('base64'), mime_type: 'image/svg+xml' };
}

// The notes of a guided deck. The core writes the input of a slide into its notes, pictures included, unless ledger_notes says otherwise, and
// notes hold 8000 characters: about one icon. A deck with icons by name gets the readable summary if its input does not choose. An empty
// authoring asks for the default typography, which a lone ledger_notes would turn off, so density keeps it on.
export function guidedNotes(input, iconsByName) {
  const chosen = Object.entries(input.authoring ?? {}).filter(([, value]) => value != null);
  if (!iconsByName || chosen.some(([key]) => key === 'ledger_notes')) return input;
  return { ...input, authoring: { ...Object.fromEntries(chosen), ...(input.authoring && !chosen.length ? { density: 'comfortable' } : {}), ledger_notes: 'summary' } };
}

// The label beside an icon already says what it means, so an icon without a description is a decoration, unless the client says it is not.
function altText({ alt, decorative }, label) {
  if (alt?.trim()) return { alt, ...(decorative === undefined ? {} : { decorative }) };
  return decorative === false ? { alt: label, decorative } : { alt: '', decorative: true };
}

// A copy of a value in which `replace` has decided about each icon. It gets the icon, its path, and the objects around it, the innermost last.
function mapIcons(value, replace, path = [], around = []) {
  if (Array.isArray(value)) return value.map((item, index) => mapIcons(item, replace, [...path, index], around));
  if (!value || typeof value !== 'object') return value;
  const inside = [...around, value];
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, key === 'icon' && item && typeof item === 'object'
    ? replace(item, [...path, key], inside) : mapIcons(item, replace, [...path, key], inside)]));
}

const ONE_PIXEL = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==';

// library: loads the installed Lucide library, as for find_icons. draw: create_graph_icon of the core. cloudIcons: the catalog of the cloud icons, and
// cloudPictures: those of some ids. vector: the asset of a handle if it is an SVG. together and concurrency: how a call sends requests side by side, and
// how many. document: the document of an open deck by its handle. guidedInput: the input that a guided tool
// was given or that it names by input_id. presetColors: the theme colors of a design preset, or of the default one, or none for a deck that has this
// design and keeps its own colors. designTokens: the design tokens of a deck.
export function createIconNames({ library, draw, cloudIcons, cloudPictures, vector, together, concurrency, document, guidedInput, presetColors, designTokens }) {
  // The icons drawn last, by name, color and stroke width, or by the hash of an SVG, so that a preview and the call that applies it draw an icon once.
  const drawn = new Map();
  let find;
  let cloudNames;

  function remember(key, picture) {
    drawn.delete(key);
    drawn.set(key, picture);
    if (drawn.size > MAX_DRAWN_ICONS) drawn.delete(drawn.keys().next().value);
  }

  // The names of the icons in the libraries, or one error for all that these do not have. A cloud icon has the name of its service as well.
  async function libraryNames(named, signal) {
    const cloud = named.some(({ icon }) => isCloud(icon.name));
    if (cloud) cloudNames ??= new Map((await cloudIcons({ signal })).icons.map(({ id, name }) => [id, name]));
    const { exports, icons, metadata } = named.every(({ icon }) => isCloud(icon.name)) ? {} : await library();
    if (icons) find ??= lucideNameFinder(exports, icons);
    const known = (name) => isCloud(name) ? cloudNames.has(name) && name : find(name);
    const unknown = Map.groupBy(named.filter(({ icon }) => !known(icon.name)), ({ icon }) => icon.name);
    if (unknown.size) throw new Error([...unknown].map(([name, places]) => {
      const near = isCloud(name) ? [] : nearLucideNames(Object.entries(metadata.icons), name);
      return `${places.map(({ path }) => `/${path.join('/')}/name`).join(', ')}: icon "${name}" is not in the ${isCloud(name) ? 'catalog of cloud icons' : 'installed Lucide library'}; ${near.length ? `near names: ${near.join(', ')}` : 'search for one with find_icons'}`;
    }).join('\n'));
    return named.map(({ icon }) => known(icon.name));
  }

  // The pictures of icons by their keys. One with `svg` is drawn, a cloud icon is read from the installed pack.
  async function pictures(wanted, signal) {
    const found = new Map();
    const waiting = [];
    for (const icon of new Map(wanted.map((icon) => [icon.key, icon])).values()) {
      const picture = drawn.get(icon.key);
      if (!picture) { waiting.push(icon); continue; }
      found.set(icon.key, picture);
      remember(icon.key, picture);
    }
    const keep = (key, { base64, mime_type }) => { found.set(key, { base64, mime_type }); remember(key, { base64, mime_type }); };
    const [ids, svgs] = [waiting.filter(({ svg }) => !svg).map(({ key }) => key), waiting.filter(({ svg }) => svg)];
    // The core reads at most 60 of a pack at once.
    const packs = Array.from({ length: Math.ceil(ids.length / 60) }, (_, index) => ids.slice(index * 60, index * 60 + 60));
    await together(signal, (each) => [...packs.map(async (pack) => (await cloudPictures(pack, { signal: each })).icons.forEach((icon) => keep(icon.id, icon))),
      ...Array.from({ length: Math.min(concurrency, svgs.length) }, async () => {
        while (svgs.length && !each.aborted) {
          const { key, svg } = svgs.shift();
          keep(key, await draw(svg, { signal: each }));
        }
      })]);
    if (signal.aborted) throw new Error('Operation cancelled');
    return found;
  }

  // The groups of a graph once apply_graph has changed it: those that the call puts, the last one with an ID first, and those it had before.
  function groupsAfter({ deck_id, slide_id, id, operations }) {
    const managed = document(deck_id).parts?.find((part) => part.slide_id === slide_id && part.element_id === id);
    return [...operations.filter(({ op }) => op === 'put_group').map(({ group }) => group).reverse(), ...(managed?.spec.data.graph?.groups ?? [])];
  }

  // The tokens of a deck whose slides a call composes with a pattern, where the colors of its icons depend on them: with an icon on the page
  // itself that names no color, or with masters that may have themes of their own. The core reads them from the design, so the slides stay here.
  function tokensFor({ width, height, design }, operations, named, options) {
    if (!operations.some(composesPattern) || !named.some(({ icon, around }) => !icon.color && onPage(around.at(-1))) && !(design?.masters.length > 1)) return undefined;
    return designTokens({ version: 1, title: '', width, height, design, slides: [{ id: 'empty', title: '', background: '@lt1', notes: '', elements: [] }] }, options);
  }

  // The colors that an icon meets: those of the slide it goes to, as the call leaves it, of a guided deck, whose brand color the call may
  // change, of the design of a report, or of the theme in the input.
  function surroundings(tool, input, around, { deck, preset, operations, tokens }) {
    if (deck && !preset && !input.theme) {
      const { slide_id } = around.findLast((object) => object.slide_id) ?? {};
      const slide = deck.slides.find(({ id }) => id === slide_id) ?? { inherit_background: true };
      return { ...slideColors(deck.design, slideAfter(slide, operations, deck.design, tokens)), ...(tool === 'apply_graph' ? { groups: groupsAfter(input) } : {}) };
    }
    const colors = tool.endsWith('guided_presentation') ? guidedThemeColors({ ...guidedInput(input.input, input.input_id), ...input.set }.brand_color) : { ...defaultThemeColors, ...preset, ...input.theme?.colors };
    return { colors, background: '@lt1' };
  }

  return {
    // The input of a tool call with a picture in the place of each icon that is the handle of an SVG.
    async vectors(input, signal) {
      const wanted = [];
      mapIcons(input, ({ asset_id }) => { const svg = asset_id && vector(asset_id); if (svg) wanted.push({ key: svg.sha256, svg: { base64: svg.base64, mime_type: svg.mime_type } }); });
      if (!wanted.length) return input;
      const found = await pictures(wanted, signal);
      return mapIcons(input, ({ asset_id, ...icon }) => {
        const svg = asset_id && vector(asset_id);
        return svg ? { ...icon, ...found.get(svg.sha256) } : { ...icon, ...(asset_id && { asset_id }) };
      });
    },

    // The input of a tool call with a picture in the place of each icon by name.
    async resolve(tool, input, signal) {
      const named = [];
      mapIcons(input, (icon, path, around) => { if (icon.name !== undefined) named.push({ icon, path, around }); });
      if (!named.length) return input;
      const names = await libraryNames(named, signal);
      // It answers with a graph that the client sends on, and an icon by name stays a name in it (keepNames).
      if (tool === 'layout_graph') return input;
      const deck = input.deck_id && document(input.deck_id).deck;
      // A new report gets the default design where nobody names one.
      const preset = (input.design_preset || tool === 'compile_report' && !deck) && await presetColors(input.design_preset, { signal }, deck);
      const operations = operationsOf(tool, input);
      const tokens = deck && !preset && await tokensFor(deck, operations, named, { signal });
      const { icons, ...renderer } = names.every(isCloud) ? {} : await library();
      const wanted = named.map(({ icon, path, around }, index) => {
        const name = names[index];
        if (isCloud(name)) return { key: name, label: cloudNames.get(name) };
        const context = surroundings(tool, input, around, { deck, preset, operations, tokens });
        const color = (icon.color?.startsWith('@') ? context.colors[icon.color.slice(1)] : icon.color ?? defaultColor(path, around, context)).toUpperCase();
        const stroke_width = icon.stroke_width ?? STROKE_WIDTH;
        return { key: `${name} ${color} ${stroke_width}`, label: iconLabel(name), svg: iconSvg(renderer, icons[name], color, stroke_width) };
      });
      const found = await pictures(wanted, signal);
      let next = 0;
      const filled = mapIcons(input, (icon) => {
        if (icon.name === undefined) return icon;
        const { key, label } = wanted[next++];
        return { ...found.get(key), ...altText(icon, label) };
      });
      // An icon that is a picture of its own is that picture.
      return { ...filled, ...(input.operations && { operations: filled.operations.map((operation) => {
        if (operation.op !== 'add_picture' || !operation.icon) return operation;
        const { icon: { base64, mime_type }, ...picture } = operation;
        return { ...picture, base64, mime_type };
      }) }) };
    },

    // For layout_graph. The core gets a one-pixel picture for each icon by name, and its answer gets the names back: the
    // answer stays small enough to be sent on, and add_graph draws the icons in the colors of the slide it puts them on. What marks a name is new
    // in each call, so that no prepared icon has it, whatever its picture and its description are.
    async keepNames(input, send) {
      const names = new Map();
      const mark = randomUUID();
      const marked = mapIcons(input, (icon) => {
        if (icon.name === undefined) return icon;
        const alt = `icon by name ${mark} ${names.size + 1}`;
        names.set(alt, icon);
        return { base64: ONE_PIXEL, mime_type: 'image/png', alt };
      });
      return mapIcons(await send(marked), (icon) => names.get(icon.alt) ?? icon);
    },
  };
}
