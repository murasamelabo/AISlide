import * as filesystem from 'node:fs/promises';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { NameTakenError } from './atomic-output.mjs';

export async function publishProject(directory, filename, result, signal, io = filesystem) {
  const items = [
    { name: filename, bytes: Buffer.from(result.base64, 'base64') },
    { name: filename.replace(/\.pptx$/, '.aislide.json'), bytes: Buffer.from(JSON.stringify(result.checkpoint)) },
  ].map((item) => ({ ...item, temporary: join(directory, `.aislide-${randomUUID()}.tmp`), destination: join(directory, item.name), created: false, published: false }));
  if (signal?.aborted) throw new Error('Operation cancelled');
  // Both names are looked up before anything is written, so the error can name every file that is in the way.
  const taken = [];
  for (const item of items) {
    try { await io.lstat(item.destination); taken.push(item.name); }
    catch (error) { if (error.code !== 'ENOENT') throw error; }
  }
  if (taken.length) throw new NameTakenError(taken);
  try {
    for (const item of items) {
      const file = await io.open(item.temporary, 'wx', 0o600);
      item.created = true;
      try { await file.writeFile(item.bytes); await file.sync(); } finally { await file.close(); }
    }
    for (const item of items) {
      if (signal?.aborted) throw new Error('Operation cancelled');
      try { await io.link(item.temporary, item.destination); }
      catch (error) {
        // Taken since the look above: the error of the file system would show the local paths of both files.
        if (error?.code === 'EEXIST') throw new NameTakenError([item.name], error);
        throw error;
      }
      item.published = true;
    }
    return { path: items[0].destination, checkpoint_path: items[1].destination, bytes: items[0].bytes.length };
  } catch (error) {
    const published = items.filter((item) => item.published);
    // What stopped the publication comes first: a checkpoint whose name was taken since the look above still reads as a taken name.
    if (published.length) throw new Error(`${error.message}. Partial project publication: ${published.map((item) => item.destination).join(', ')}. No published paths were removed; verify the pair before use.`, { cause: error });
    throw error;
  } finally {
    const removals = items.filter((item) => item.created).map((item) => io.unlink(item.temporary));
    // A temporary file that cannot be removed does not hide what stopped the publication and what is already published.
    await (items.every((item) => item.published) ? Promise.all(removals) : Promise.allSettled(removals));
  }
}