import { requestCore } from '../core-client.mjs';
import { AislideClient } from '../../packages/client/index.mjs';

// The one edit that a test or a demo sends with apply_operations: the operation and its fields, beside those of the deck.
export const batch = (op, { deck_id, expected_revision, expected_hash = '0'.repeat(64), ...fields }) => ({ deck_id, expected_revision, expected_hash, operations: [{ op, ...fields }] });

// What the server takes as the fields of an operation, for a test that reads its registered tools.
export const editSchema = (registrations, op) => ({ safeParse: input => registrations.get('apply_operations').config.inputSchema.safeParse(batch(op, input)) });

// Sends it with `send`, by default the `call` of the test. The hash is that of the deck now, unless the input names one.
export async function edit(call, op, input, send = call) {
  const expected_hash = input.expected_hash ?? (await call('get_deck_summary', { deck_id: input.deck_id })).hash;
  return send('apply_operations', batch(op, { ...input, expected_hash }));
}

const mimeTypes = { pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', potx: 'application/vnd.openxmlformats-officedocument.presentationml.template', thmx: 'application/vnd.ms-officetheme', png: 'image/png', svg: 'image/svg+xml', emf: 'image/emf', ttf: 'font/ttf' };

// Registers one file, {path}, or the bytes of one, {base64, kind}, and gives its asset.
export async function register(call, { kind, ...file }) {
  return (await call('register_assets', { assets: [{ ...file, ...(kind ? { mime_type: mimeTypes[kind] } : {}) }] })).assets[0];
}

// Calls `tool` with a file from its bytes, as a client without a folder does. The asset goes again.
export async function withFile(call, tool, base64, { kind = 'pptx', ...input } = {}) {
  const { asset_id } = await register(call, { base64, kind });
  try { return await call(tool, { asset_id, ...input }); } finally { await call('close_asset', { asset_id }); }
}
export const openFile = (call, base64, input) => withFile(call, 'open_presentation', base64, input);

// The SDK over the core, for what a test makes beside the server, and a session that puts a new object on a slide.
export const sdk = new AislideClient(requestCore);
export const addObject = async (session, slide_id, input, options) => session.applyOperations([{ op: 'add_elements', slide_id, elements: [await sdk.createObject(input)] }], options);
