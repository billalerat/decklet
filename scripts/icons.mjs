// Makes the catalogue of free icons shipped with Decklet: `src-tauri/src/library/icons.zip`.
// Only needed to update it. Usage: npm run icons
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const PACKAGES = ['lucide-static@1.95.0', 'simple-icons@16.41.0'];
/** A few logos have a licence of their own: only those that allow shipping them are kept. */
const LICENCES = new Set([undefined, 'CC0-1.0', 'MIT', 'Apache-2.0', 'ISC', 'Unlicense', 'BSD-3-Clause']);

const target = resolve(import.meta.dirname, '../src-tauri/src/library/icons.zip');
const folder = process.argv[2] ?? mkdtempSync(join(tmpdir(), 'decklet-icons-'));
if (!process.argv[2]) {
  writeFileSync(join(folder, 'package.json'), '{"private":true}');
  execFileSync('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', ...PACKAGES], { cwd: folder, shell: true, stdio: 'inherit' });
}
const modules = join(folder, 'node_modules');
const json = (path) => JSON.parse(readFileSync(join(modules, path), 'utf8'));

const nodes = json('lucide-static/icon-nodes.json');
const tags = json('lucide-static/tags.json');
const markup = ([tag, attributes]) => `<${tag} ${Object.entries(attributes).map(([name, value]) => `${name}="${value}"`).join(' ')}/>`;
const lucide = Object.keys(nodes).sort().map((name) => ({ name, tags: tags[name] ?? [], svg: nodes[name].map(markup).join('') }));

const all = json('simple-icons/data/simple-icons.json');
const slug = (icon) => icon.slug ?? icon.title.toLowerCase().normalize('NFD').replace(/\p{Diacritic}/gu, '')
  .replaceAll('+', 'plus').replaceAll('.', 'dot').replaceAll('&', 'and').replace(/[^a-z0-9]/g, '');
const logos = all.filter((icon) => LICENCES.has(icon.license?.type)).map((icon) => {
  const file = readFileSync(join(modules, `simple-icons/icons/${slug(icon)}.svg`), 'utf8');
  const { aka = [], old = [], dup = [] } = icon.aliases ?? {};
  return { name: icon.title, slug: slug(icon), hex: icon.hex, tags: [...aka, ...old, ...dup.map(({ title }) => title)], svg: file.match(/<path[^>]*\/>/)[0] };
});

const work = mkdtempSync(join(tmpdir(), 'decklet-zip-'));
mkdirSync(work, { recursive: true });
writeFileSync(join(work, 'lucide.json'), JSON.stringify(lucide));
writeFileSync(join(work, 'logos.json'), JSON.stringify(logos));
writeFileSync(join(work, 'LICENCES.txt'), [
  'Lucide, https://lucide.dev', readFileSync(join(modules, 'lucide-static/LICENSE'), 'utf8'),
  'Simple Icons, https://simpleicons.org, CC0-1.0. The logos are trademarks of their owners.',
  readFileSync(join(modules, 'simple-icons/DISCLAIMER.md'), 'utf8'),
].join('\n\n'));
rmSync(target, { force: true });
execFileSync('C:\\Windows\\System32\\tar.exe', ['-a', '-cf', target, '-C', work, 'lucide.json', 'logos.json', 'LICENCES.txt']);
rmSync(work, { recursive: true });
if (!process.argv[2]) rmSync(folder, { recursive: true });
console.log(`${lucide.length} drawings, ${logos.length} logos (${all.length - logos.length} left out for their licence)`);
