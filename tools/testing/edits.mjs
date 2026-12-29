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

// The SDK over the core, for what a test makes beside the server, and a session that puts a new object on a slide.
export const sdk = new AislideClient(requestCore);
export const addObject = async (session, slide_id, input, options) => session.applyOperations([{ op: 'add_elements', slide_id, elements: [await sdk.createObject(input)] }], options);
