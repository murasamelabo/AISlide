import * as filesystem from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { basename, isAbsolute, join, resolve } from 'node:path';

const RESERVED_WINDOWS_NAME = /^(?:CON|PRN|AUX|NUL|COM[1-9\u00B9\u00B2\u00B3]|LPT[1-9\u00B9\u00B2\u00B3])$/i;
const PLAIN_STEM_RE = /^[\p{L}\p{N}][\p{L}\p{N}\p{M}_-]*$/u;
const BUNDLE_FILENAME_RE = /^[\p{L}\p{N}][\p{L}\p{N}\p{M}_.-]*$/u;

export function isReservedWindowsName(name) {
  const base = name.split('.')[0];
  return RESERVED_WINDOWS_NAME.test(base);
}

export function validatePlainStem(value, maxScalars, extraSuffixBytes = 0) {
  if (typeof value !== 'string') return 'Filename must be a string';
  const normalized = value.normalize('NFC');
  if (!normalized || normalized.includes('..') || /[\\/<>:"|?*\p{Cc}\p{Cf}]/u.test(normalized)) {
    return 'Filename contains forbidden path, control or platform characters';
  }
  if (/[\s.]$/.test(normalized)) return 'Filename cannot end with whitespace or a period';
  if (!PLAIN_STEM_RE.test(normalized)) {
    return 'Filename must start with a Unicode letter or digit and use only Unicode letters, digits, combining marks, _ or -';
  }
  const scalars = Array.from(normalized).length;
  if (scalars < 1 || scalars > maxScalars) return `Filename stem must be 1-${maxScalars} Unicode scalars after NFC normalization`;
  if (isReservedWindowsName(normalized)) return 'Reserved Windows filename';
  if (Buffer.byteLength(normalized, 'utf8') + extraSuffixBytes > 255) {
    return `Filename exceeds 255 UTF-8 bytes including derived suffix (${extraSuffixBytes} bytes)`;
  }
  return null;
}

export function validatePlainFilename(value, allowedExtensions, maxStemScalars = 80, extraSuffixBytes = 0) {
  if (typeof value !== 'string') return 'Filename must be a string';
  const normalized = value.normalize('NFC');
  const extension = allowedExtensions.find(ext => normalized.endsWith(`.${ext}`));
  if (!extension) return `Filename must end with ${allowedExtensions.map(ext => `.${ext}`).join(' or ')}`;
  const stem = normalized.slice(0, -(extension.length + 1));
  const stemError = validatePlainStem(stem, maxStemScalars, Math.max(extension.length + 1, extraSuffixBytes));
  return stemError;
}

export function normalizePlainFilename(value) {
  return value.normalize('NFC');
}

// A destination that is already there. Nothing is ever overwritten, so the caller has to choose another name. The message names the
// files and not the directory: the error of the file system (EEXIST: file already exists, link '...' -> '...') shows the local paths
// of the temporary file and of the output. The code stays EEXIST for a caller that looks at the existing file itself.
export class NameTakenError extends Error {
  constructor(filenames, cause) {
    super(`${filenames.join(', ')} already ${filenames.length === 1 ? 'exists' : 'exist'} in the output directory; choose another ${filenames.length === 1 ? 'filename' : 'name'}`, { cause });
    this.name = 'NameTakenError';
    this.code = 'EEXIST';
    this.filenames = [...filenames];
  }
}

// Removes a temporary file. Windows refuses to remove a file that another program, such as a virus scanner, has open for a moment: the
// removal is tried a few times. A file that stays is an answer and not an error. Its message does not show the directory.
async function removeTemporary(temporary, io) {
  for (let attempt = 0; ; attempt += 1) {
    try { await io.unlink(temporary); return null; }
    catch (error) {
      if (error?.code === 'ENOENT') return null;
      if (attempt >= 4 || !['EPERM', 'EACCES', 'EBUSY'].includes(error?.code)) return { message: `Could not remove owned temporary ${basename(temporary)}`, error };
      await new Promise((resolve) => setTimeout(resolve, 40 * (attempt + 1)));
    }
  }
}

const removals = async (temporaries, io) => (await Promise.all(temporaries.map((temporary) => removeTemporary(temporary, io)))).filter(Boolean);

// Removes the temporary files of a publication and resolves to a message for each one that stays. It never fails, so that such a file
// hides neither what was published nor the reason for a failure.
export async function removeTemporaries(temporaries, io = filesystem) {
  return (await removals(temporaries, io)).map(({ message }) => message);
}

// Resolves to what `removeTemporaries` answers: an empty list, or the temporary file that stays beside the published one.
export async function publishNewFile(temporary, destination, bytes, signal, io = filesystem) {
  const file = await io.open(temporary, 'wx', 0o600);
  try {
    try {
      await file.writeFile(bytes);
      await file.sync();
    } finally { await file.close(); }
    if (signal?.aborted) throw new Error('Operation cancelled');
    try { await io.link(temporary, destination); }
    catch (error) {
      if (error?.code === 'EEXIST') throw new NameTakenError([basename(destination)], error);
      throw error;
    }
  } catch (error) {
    await removeTemporaries([temporary], io);
    throw error;
  }
  return removeTemporaries([temporary], io);
}

// A bundle that failed because a name is taken has the code NAME_TAKEN and lists the names in existing_filenames; every other failure
// keeps BUNDLE_PUBLICATION_FAILED. published_paths says whether anything was published before the failure.
export class BundlePublicationError extends Error {
  constructor(cause, publishedPaths, pendingFilenames, cleanupErrors) {
    const taken = cause instanceof NameTakenError ? cause.filenames : null;
    super(`${taken ? `${cause.message}. Nothing is overwritten.` : 'Bundle publication failed.'} Multi-file publication is not crash-atomic; partial published files are never deleted.`, { cause });
    this.name = 'BundlePublicationError';
    this.code = taken ? 'NAME_TAKEN' : 'BUNDLE_PUBLICATION_FAILED';
    if (taken) this.existing_filenames = [...taken];
    this.published_paths = [...publishedPaths];
    this.pending_filenames = [...pendingFilenames];
    this.cleanup_errors = [...cleanupErrors];
  }
}

export async function publishNewBundle(directory, items, signal, io = filesystem) {
  const paths = [];
  const temporaries = [];
  const cleanupErrors = [];
  let filenames = [];
  let failed = false;
  let primaryError;
  const checkCancellation = () => {
    if (signal?.aborted) throw new Error('Operation cancelled');
  };
  const checkDirectory = async () => {
    checkCancellation();
    const stat = await io.lstat(directory);
    if (stat.isSymbolicLink() || !stat.isDirectory()) throw new Error('Output directory must be a real directory');
    checkCancellation();
    if (await io.realpath(directory) !== directory) throw new Error('Output directory must match its real path');
  };
  try {
    if (!Array.isArray(items) || items.length < 1 || items.length > 13) throw new Error('Bundle requires 1 to 13 files');
    filenames = items.map((item) => item?.filename).filter((filename) => typeof filename === 'string');
    checkCancellation();
    if (typeof directory !== 'string' || directory.includes('\0') || !isAbsolute(directory) || resolve(directory) !== directory) {
      throw new Error('Output directory must be an absolute resolved path');
    }
    const names = new Set();
    const entries = [];
    let totalBytes = 0;
    for (const item of items) {
      if (!item || typeof item !== 'object' || Array.isArray(item)) throw new Error('Invalid bundle item');
      const { filename, bytes } = item;
      if (typeof filename !== 'string'
        || filename !== filename.normalize('NFC')
        || !BUNDLE_FILENAME_RE.test(filename)
        || Array.from(filename).length > 120
        || Buffer.byteLength(filename, 'utf8') > 255
        || filename.includes('..')
        || !/\.[A-Za-z0-9]+$/.test(filename)
        || isReservedWindowsName(filename)) {
        throw new Error('Invalid bundle filename');
      }
      const key = filename.toLowerCase();
      if (names.has(key)) throw new Error('Duplicate bundle filename');
      names.add(key);
      if (!Buffer.isBuffer(bytes)) throw new Error('Bundle bytes must be a Buffer');
      totalBytes += bytes.length;
      if (totalBytes > 32 * 1024 * 1024) throw new Error('Bundle exceeds 32 MiB');
      entries.push({ filename, bytes, destination: join(directory, filename) });
    }
    if (!entries.at(-1).filename.endsWith('.manifest.json')) throw new Error('The manifest must be the final bundle file');
    await checkDirectory();
    // Every name that is taken, not the first one only: the caller learns at once what stands in the way of the whole bundle.
    const taken = [];
    for (const { filename, destination } of entries) {
      checkCancellation();
      try { await io.lstat(destination); }
      catch (error) {
        if (error?.code === 'ENOENT') continue;
        throw error;
      }
      taken.push(filename);
    }
    if (taken.length) throw new NameTakenError(taken);
    for (const { bytes } of entries) {
      checkCancellation();
      const temporary = join(directory, `.aislide-${randomUUID()}.tmp`);
      const file = await io.open(temporary, 'wx', 0o600);
      temporaries.push(temporary);
      let stageFailed = false;
      try {
        checkCancellation();
        await file.writeFile(bytes);
        checkCancellation();
        await file.datasync();
      } catch (error) {
        stageFailed = true;
        throw error;
      } finally {
        try { await file.close(); }
        catch (error) {
          if (!stageFailed) throw error;
          cleanupErrors.push(`Could not close owned temporary ${basename(temporary)}`);
        }
      }
    }
    await checkDirectory();
    for (const [index, { filename, destination }] of entries.entries()) {
      checkCancellation();
      // A file that appeared after the check above: the bundle stops here, with what it has published so far.
      try { await io.link(temporaries[index], destination); }
      catch (error) {
        if (error?.code === 'EEXIST') throw new NameTakenError([filename], error);
        throw error;
      }
      paths.push(destination);
    }
    checkCancellation();
  } catch (error) {
    failed = true;
    primaryError = error;
  } finally {
    for (const { message, error } of await removals(temporaries, io)) {
      cleanupErrors.push(message);
      if (!failed) { failed = true; primaryError = error; }
    }
  }
  if (!failed && signal?.aborted) { failed = true; primaryError = new Error('Operation cancelled'); }
  if (failed) throw new BundlePublicationError(primaryError, paths, filenames.slice(paths.length), cleanupErrors);
  return { paths, multi_file_atomic: false };
}