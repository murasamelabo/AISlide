// Icons by name. Where a part or a graph takes an icon, an AI client may write {"name":"shield-check"} instead of a picture or the handle
// of a prepared one. The MCP server finds the icon in the installed Lucide library, draws it in a color of the deck as lucide_icon_assets
// does, and puts the picture in its place before the request goes to the core: the core and the document hold pictures, never names.
import { randomUUID } from 'node:crypto';
import { z } from 'zod';
import { lucideNameFinder, nearLucideNames } from './lucide-search.mjs';

// Drawn icons that a process keeps, about 6 KB each as base64.
const MAX_DRAWN_ICONS = 256;
const STROKE_WIDTH = 1.8;
// The contrast that WCAG 2 asks of graphics is 3. The rest is for rounding: a pale disc can be drawn a step lighter or darker than it is mixed here.
const READABLE = 3.05;

// The default theme of the core (crates/aislide-core/src/design.rs), for a deck without a design and for a color that a theme lacks.
export const defaultThemeColors = { dk1: '202525', lt1: 'FFFFFF', dk2: '586563', lt2: 'EDF3F0', accent1: '087F73', accent2: 'CF5847', accent3: '416CA5', accent4: 'C68B19', accent5: '677C54', accent6: '9A506B', hlink: '0066CC', folHlink: '734C8C' };

const channels = (color) => [0, 2, 4].map((at) => parseInt(color.slice(at, at + 2), 16));
const rgb = (values) => values.map((value) => Math.round(value).toString(16).padStart(2, '0')).join('').toUpperCase();
const mix = (color, surface, share) => { const below = channels(surface); return rgb(channels(color).map((channel, index) => channel + (below[index] - channel) * share)); };
const tint = (color, white) => mix(color, 'FFFFFF', white);

// The theme of a guided deck: its brand color and tints of it (crates/aislide-core/src/guided.rs).
export function guidedThemeColors(brandColor) {
  const primary = (brandColor ?? '1976D2').toUpperCase();
  return { ...defaultThemeColors, dk1: '222222', dk2: '5F6F78', lt2: 'EEF3F6', accent1: primary, accent2: tint(primary, 0.28), accent3: tint(primary, 0.52), accent4: tint(primary, 0.75), accent5: primary, accent6: '222222' };
}

function luminance(color) {
  const [red, green, blue] = channels(color).map((channel) => channel / 255).map((value) => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  return red * 0.2126 + green * 0.7152 + blue * 0.0722;
}

export function contrast(first, second) {
  const [darker, lighter] = [luminance(first), luminance(second)].sort((left, right) => left - right);
  return (lighter + 0.05) / (darker + 0.05);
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
  const paint = (color) => color.startsWith('@') ? colors[color.slice(1)] : color;
  // A tint is mixed with white, or with the page where that is darker than the words on it (mix in crates/aislide-core/src/parts/briefing.rs).
  const night = luminance(colors.lt1) < luminance(colors.dk1);
  const pale = (color, share) => mix(paint(color), night ? colors.lt1 : 'FFFFFF', share);
  const site = path.findLast((step) => typeof step === 'string' && step !== 'icon');
  const owner = around.at(-1);
  const holder = around.at(-2);
  let grounds;
  let candidates;
  if (site === 'nodes' || site === 'node') {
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
  const least = (color, behind) => Math.min(...behind.map((ground) => contrast(color, paint(ground))));
  const choose = (behind) => [...inks, ...shades].find((color) => least(color, behind) >= READABLE) ?? (least(colors.dk1, behind) >= least(colors.lt1, behind) ? colors.dk1 : colors.lt1);
  const color = choose(grounds);
  return least(color, grounds) >= READABLE ? color : choose(grounds.slice(0, 1));
}

// Whether an icon stands on the page itself: that of a node without a card, outside of all groups.
const onPage = ({ presentation, group }) => presentation === 'icon' && !group;

// What a call does to its slides, in this order. A recipe composes its slide with a pattern, and a report all of its slides, which are new.
const operationsOf = (tool, input) => input.operations ?? (tool === 'compose_slide' ? [{ op: tool, ...input }]
  : tool === 'compile_report' || tool.endsWith('_recipe') ? [{ op: 'compose_slide', slide_id: input.slide_id, spec: { pattern: {} } }] : []);
const composesPattern = ({ op, spec }) => op === 'compose_slide' && Boolean(spec.pattern);

// Whether a deck has the design that every new one starts with, not a preset or somebody's template. is_plain in design_presets.rs looks at the
// placeholders of the layouts as well.
const isPlain = (design) => !design || design.masters.length === 1 && design.masters[0].id === 'master-1' && design.masters[0].background === '@lt1'
  && ['blank', 'title-content', 'two-columns', 'section'].every((id) => design.layouts.some((layout) => layout.id === id));

// A slide as the operations of a call leave it, as far as its colors go. compose_slide with blocks takes it off its layout. With a pattern it
// goes to the layout that the design tokens name; there it shows the page of a preset, and otherwise keeps a page color of its own, unless that
// is the one of a section slide in the plain design (place in composition_pattern.rs).
function slideAfter(slide, operations, design, tokens) {
  return operations.filter(({ slide_id }) => slide_id === slide.id).reduce((before, operation) => {
    if (operation.op === 'set_slide_background') return { ...before, background: operation.color, inherit_background: false };
    if (operation.op !== 'compose_slide') return before;
    if (!composesPattern(operation)) return { ...before, layout_id: undefined };
    return { ...before, layout_id: tokens?.layout_id ?? before.layout_id, inherit_background: before.inherit_background || tokens?.master_graphics,
      background: before.background === '@accent1' && isPlain(design) ? '@lt1' : before.background };
  }, slide);
}

// The theme colors of a slide and the background it shows, found as the core finds them (slide_theme and rendered_background in design.rs).
function slideColors(design, slide) {
  const layout = design?.layouts.find(({ id }) => id === slide.layout_id) ?? design?.layouts[0];
  const master = design?.masters.find(({ id }) => id === layout?.master_id);
  return {
    colors: { ...defaultThemeColors, ...(master?.theme ?? design?.theme)?.colors },
    background: (slide.inherit_background ? layout?.background ?? master?.background : undefined) ?? slide.background ?? '@lt1',
  };
}

const PICTURE_ONLY = 'This field takes a picture (base64 with mime_type, or the asset_id of a registered PNG or JPEG), not an icon by name; lucide_icon_assets draws an icon as such an asset';
// The error option of a schema that takes a picture and has no field `name`: a name in it is answered with what the field takes.
export const pictureOnly = { error: (issue) => issue.code === 'unrecognized_keys' && issue.keys.includes('name') ? PICTURE_ONLY : undefined };

const iconName = z.string().min(1).max(64).describe('Lucide icon by name, such as shield-check (search with lucide_icons), drawn in color, by default the accent or node color around it. Decorative unless alt is given. One icon per concept through the deck, none for a number or a date.');
const strokeWidth = z.number().min(1).max(3);
const iconForms = [{ required: ['name'] }, { required: ['asset_id'], not: { required: ['base64'] } }, { required: ['base64', 'mime_type'], not: { required: ['asset_id'] } }];
const pictureField = { description: 'A prepared picture, not an icon by name', not: { required: ['name'] } };

// The icon of parts and graphs, and the picture of the fields named image. A picture is an icon without the name, so that the published schema
// of a tool holds the fields once.
export function iconSchemas({ base64, mime_type, alt, decorative, asset_id, color }) {
  const graphIcon = z.object({ name: iconName.optional(), color: color.optional(), stroke_width: strokeWidth.optional(), alt: alt.optional(), decorative: decorative.optional(), asset_id: asset_id.optional(), base64: base64.optional(), mime_type: mime_type.optional() }).strict()
    .refine((value) => [value.name, value.asset_id, value.base64].filter((given) => given !== undefined).length === 1
      && (value.base64 === undefined || value.mime_type !== undefined), 'Supply one of name (a Lucide icon), asset_id, or base64 with mime_type')
    .refine((value) => value.name === undefined ? value.color === undefined && value.stroke_width === undefined : value.mime_type === undefined, 'color and stroke_width belong to an icon by name, mime_type to a prepared picture, which keeps its own colors')
    .meta({ oneOf: iconForms });
  // register adds the published text to the schema itself. meta would make one more schema of it, and zod would publish all fields again.
  return { graphIcon, graphPicture: graphIcon.refine((value) => value.name === undefined, PICTURE_ONLY).register(z.globalRegistry, pictureField) };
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

export const iconLabel = (name) => `${name.replace(/([a-z0-9])([A-Z])/g, '$1 $2')} icon`;

// The drawing of an icon, for create_graph_icon of the core. lucide_icon_assets draws with it as well.
export function iconSvg({ createElement, render }, component, color, stroke_width = STROKE_WIDTH) {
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
function altText({ alt, decorative }, name) {
  if (alt?.trim()) return { alt, ...(decorative === undefined ? {} : { decorative }) };
  return decorative === false ? { alt: iconLabel(name), decorative } : { alt: '', decorative: true };
}

// A copy of a value in which `replace` has decided about each icon. It gets the icon, its path, and the objects around it, the innermost last.
function mapIcons(value, replace, path = [], around = []) {
  if (Array.isArray(value)) return value.map((item, index) => mapIcons(item, replace, [...path, index], around));
  if (!value || typeof value !== 'object') return value;
  const inside = [...around, value];
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, key === 'icon' && item && typeof item === 'object'
    ? replace(item, [...path, key], inside) : mapIcons(item, replace, [...path, key], inside)]));
}

// These answer with a graph that the client sends on, and an icon by name stays a name in it (keepNames).
const graphTools = new Set(['layout_graph', 'transform_graph']);
const ONE_PIXEL = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==';

// library: loads the installed Lucide library, as for lucide_icons. draw: create_graph_icon of the core. together and concurrency: how a call
// sends requests side by side, and how many. document: the document of an open deck by its handle. guidedInput: the input that a guided tool
// was given or that it names by input_id. presetColors: the theme colors of a design preset, or none for a deck that has this design and keeps
// its own colors. designTokens: the design tokens of a deck.
export function createIconNames({ library, draw, together, concurrency, document, guidedInput, presetColors, designTokens }) {
  // The icons drawn last, by name, color and stroke width, so that a preview and the call that applies it draw an icon once.
  const drawn = new Map();
  let find;

  function remember(key, picture) {
    drawn.delete(key);
    drawn.set(key, picture);
    if (drawn.size > MAX_DRAWN_ICONS) drawn.delete(drawn.keys().next().value);
  }

  // The names of the icons in the library, or one error for all that it does not have.
  async function libraryNames(named) {
    const { exports, icons, metadata } = await library();
    find ??= lucideNameFinder(exports, icons);
    const unknown = Map.groupBy(named.filter(({ icon }) => !find(icon.name)), ({ icon }) => icon.name);
    if (unknown.size) throw new Error([...unknown].map(([name, places]) => {
      const near = nearLucideNames(Object.entries(metadata.icons), name);
      return `${places.map(({ path }) => `/${path.join('/')}/name`).join(', ')}: icon "${name}" is not in the installed Lucide library; ${near.length ? `near names: ${near.join(', ')}` : 'search for one with lucide_icons'}`;
    }).join('\n'));
    return named.map(({ icon }) => find(icon.name));
  }

  async function pictures(wanted, signal) {
    const { icons, ...renderer } = await library();
    const found = new Map();
    const waiting = [];
    for (const icon of new Map(wanted.map((icon) => [icon.key, icon])).values()) {
      const picture = drawn.get(icon.key);
      if (!picture) { waiting.push(icon); continue; }
      found.set(icon.key, picture);
      remember(icon.key, picture);
    }
    await together(signal, (each) => Array.from({ length: Math.min(concurrency, waiting.length) }, async () => {
      while (waiting.length && !each.aborted) {
        const { key, name, color, stroke_width } = waiting.shift();
        const { base64, mime_type } = await draw(iconSvg(renderer, icons[name], color, stroke_width), { signal: each });
        found.set(key, { base64, mime_type });
        remember(key, { base64, mime_type });
      }
    }));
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
    if (deck && !preset) {
      const { slide_id } = around.findLast((object) => object.slide_id) ?? {};
      const slide = deck.slides.find(({ id }) => id === slide_id) ?? { inherit_background: true };
      return { ...slideColors(deck.design, slideAfter(slide, operations, deck.design, tokens)), ...(tool === 'apply_graph' ? { groups: groupsAfter(input) } : {}) };
    }
    const colors = tool.endsWith('guided_presentation') ? guidedThemeColors({ ...guidedInput(input.input, input.input_id), ...input.set }.brand_color) : { ...defaultThemeColors, ...preset, ...input.theme?.colors };
    return { colors, background: '@lt1' };
  }

  return {
    // The input of a tool call with a picture in the place of each icon by name.
    async resolve(tool, input, signal) {
      const named = [];
      mapIcons(input, (icon, path, around) => { if (icon.name !== undefined) named.push({ icon, path, around }); });
      if (!named.length) return input;
      const names = await libraryNames(named);
      if (graphTools.has(tool)) return input;
      const deck = input.deck_id && document(input.deck_id).deck;
      const preset = input.design_preset && await presetColors(input.design_preset, { signal }, deck);
      const operations = operationsOf(tool, input);
      const tokens = deck && !preset && await tokensFor(deck, operations, named, { signal });
      const wanted = named.map(({ icon, path, around }, index) => {
        const context = surroundings(tool, input, around, { deck, preset, operations, tokens });
        const color = (icon.color?.startsWith('@') ? context.colors[icon.color.slice(1)] : icon.color ?? defaultColor(path, around, context)).toUpperCase();
        const stroke_width = icon.stroke_width ?? STROKE_WIDTH;
        return { key: `${names[index]} ${color} ${stroke_width}`, name: names[index], color, stroke_width };
      });
      const found = await pictures(wanted, signal);
      let next = 0;
      return mapIcons(input, (icon) => {
        if (icon.name === undefined) return icon;
        const { key, name } = wanted[next++];
        return { ...found.get(key), ...altText(icon, name) };
      });
    },

    // For layout_graph and transform_graph. The core gets a one-pixel picture for each icon by name, and its answer gets the names back: the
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
