// Deletes what the compiler leaves behind. The installers stay.
//   npm run clean             everything
//   node scripts/clean.mjs 8  only above 8 GB: done after each `npm run build`
import { readdir, rm, stat } from 'node:fs/promises';
import { join, resolve } from 'node:path';

const target = resolve(import.meta.dirname, '../src-tauri/target');
const limit = Number(process.argv[2] ?? 0);
const GIGA = 1024 ** 3;

async function size(folder) {
  const entries = await readdir(folder, { withFileTypes: true }).catch(() => []);
  const sizes = await Promise.all(
    entries.map((entry) => {
      const path = join(folder, entry.name);
      return entry.isDirectory() ? size(path) : stat(path).then((file) => file.size, () => 0);
    }),
  );
  return sizes.reduce((sum, one) => sum + one, 0);
}

const before = await size(target);
if (before > limit * GIGA) {
  for (const folder of ['debug', 'flycheck0', 'release/build', 'release/deps', 'release/.fingerprint', 'release/incremental', 'release/examples']) {
    await rm(join(target, folder), { recursive: true, force: true, maxRetries: 3 });
  }
  console.log(`Fichiers de compilation : ${((before - (await size(target))) / GIGA).toFixed(1)} Go effacés.`);
}
