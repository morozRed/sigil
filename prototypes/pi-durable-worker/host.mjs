import { readFileSync, mkdirSync, openSync, writeFileSync, fsyncSync, closeSync, linkSync, unlinkSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { createHash } from 'node:crypto';

const [command, ...args] = process.argv.slice(2);
if (command === 'context') {
  process.stdout.write(readFileSync(args[0], 'utf8'));
} else if (command === 'publish') {
  const [directory, inputFile] = args;
  const { publicationId, text } = JSON.parse(readFileSync(inputFile, 'utf8'));
  if (!/^[a-z0-9-]+$/.test(publicationId)) throw new Error('Invalid publication identity');
  mkdirSync(directory, { recursive: true });
  const target = resolve(directory, publicationId + '.md');
  const temporary = join(directory, '.' + publicationId + '-' + process.pid + '.tmp');
  const handle = openSync(temporary, 'wx');
  writeFileSync(handle, text);
  fsyncSync(handle);
  closeSync(handle);
  let status;
  try {
    linkSync(temporary, target);
    status = 'created';
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
    if (readFileSync(target, 'utf8') !== text) throw new Error('PUBLICATION_CONFLICT: existing content differs');
    status = 'reused';
  } finally {
    unlinkSync(temporary);
  }
  const dirHandle = openSync(directory, 'r');
  fsyncSync(dirHandle);
  closeSync(dirHandle);
  process.stdout.write(JSON.stringify({
    publicationId, path: target, status,
    hash: createHash('sha256').update(text).digest('hex'),
  }));
} else {
  throw new Error('Expected context or publish');
}
