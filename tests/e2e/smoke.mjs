// Drives the real app through WebView2: editor, virtual deck, actions, storage on disk.
// Windows only. Scenarios are independent (own app, own config folder) and most run side by side.
// Usage: npm run test:e2e   (SHOTS=<folder> also saves screenshots)
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { cp, mkdir, mkdtemp, readdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';
import { startFakeDiscord } from './fake-discord.mjs';
import { build } from 'vite';

// DECKLET_EXE: another build, for example while `npm run dev` uses the usual one.
const exe = process.env.DECKLET_EXE ?? resolve(import.meta.dirname, '../../src-tauri/target/debug/decklet.exe');
const fixtures = resolve(import.meta.dirname, 'fixtures');
const shots = process.env.SHOTS;
const isOnPage = (deck, name) => deck.getByRole('button', { name, exact: true }).getAttribute('aria-current').then((value) => value === 'page', () => false);
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

async function until(label, check, timeout = 5000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await check()) return;
    await pause(40);
  }
  assert.fail(`Timeout: ${label}`);
}

async function freePort() {
  const server = createServer().listen(0, '127.0.0.1');
  await once(server, 'listening');
  const { port } = server.address();
  server.close();
  await once(server, 'close');
  return port;
}

/** One running app with its own config folder. */
class Session {
  errors = [];
  log = [];

  async start() {
    if (!this.home) {
      this.home = await mkdtemp(join(tmpdir(), 'decklet-e2e-'));
      const page = 'com.test.page.sdPlugin';
      await cp(join(fixtures, page), join(this.home, 'plugins', page), { recursive: true });
    }
    const port = await freePort();
    this.process = spawn(exe, {
      env: {
        ...process.env,
        DECKLET_HOME: this.home,
        DECKLET_TEST_PICK: this.home,
        // Never the real sound and music of this PC, nor its real Discord.
        DECKLET_FAKE_PC: '1',
        DECKLET_FAKE_PROGRAMS: join(this.home, 'programs.txt'),
        DECKLET_FAKE_HWINFO: join(this.home, 'hwinfo'),
        DECKLET_DISCORD_PIPE: this.discord?.pipe ?? `decklet-none-${port}-`,
        DECKLET_DISCORD_API: this.discord?.api ?? 'http://127.0.0.1:1',
        DECKLET_PICKER_PROCESS: String(this.discord?.pickerProcess ?? 0),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      },
      stdio: ['ignore', 'ignore', 'pipe'],
    });
    this.exited = once(this.process, 'exit');
    // Problems of the core must fail the test too, even when the app recovers.
    this.process.stderr.on('data', (data) => {
      if (/WARN|ERROR|panicked/.test(String(data))) this.errors.push(String(data));
    });
    await until('debugging port', async () => {
      this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => null);
      return this.browser;
    }, 15_000);
    [this.context] = this.browser.contexts();
    // The deck and the plugins have pages too, in any order.
    await until('editor page', () => (this.editor = this.context.pages().find((page) => page.url().includes('index.html') || /tauri\.localhost/.test(page.url()))));
    this.context.on('page', (page) => this.watch(page));
    this.watch(this.editor);
    await this.editor.getByTestId('grid').waitFor();
    await openCategories(this.editor);
  }

  watch(page) {
    page.setDefaultTimeout(5000);
    page.on('pageerror', (error) => this.errors.push(error.message));
    page.on('console', (message) => message.type() === 'error' && this.errors.push(message.text()));
  }

  /** Clicks the close button of a window. */
  async closeWindow(title) {
    await powershell('close-window.ps1', ['-ProcessId', String(this.process.pid), '-Title', title]);
  }

  /** Quits like a user would, so that the last save is tested too. */
  async stop(quit = () => this.editor.evaluate(() => void window.__TAURI_INTERNALS__.invoke('quit'))) {
    if (!this.process) return;
    const { pid } = this.process;
    await quit().catch(() => {}); // the page may disappear before it answers
    this.process = undefined;
    const closed = await Promise.race([this.exited.then(() => true), pause(5000)]);
    if (!closed) {
      await promisify(execFile)('taskkill', ['/PID', String(pid), '/T', '/F']).catch(() => {});
      assert.fail('The app did not quit');
    }
  }
}

const powershell = (script, args) =>
  promisify(execFile)('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, script), ...args]);

/** The left column. A plugin can add a category at any time, closed. */
async function openCategories(editor) {
  const closed = editor.locator('aside').first().locator('button[aria-expanded="false"]');
  while (await closed.count()) await closed.first().click();
}

const cell = (page, position) => page.locator(`[data-position="${position}"]`);
const shot = (page, name) => (shots ? page.screenshot({ path: join(shots, `${name}.png`) }) : undefined);

/** Everything a scenario needs, bound to the current window of the session. */
function tools(session) {
  const { editor } = session;
  const label = (position) => cell(editor, position).getAttribute('aria-label');
  const palette = (name) => editor.locator('aside').first().getByRole('button', { name, exact: true });
  const place = async (position, action) => {
    await cell(editor, position).click();
    await openCategories(editor);
    await palette(action).click();
    await until(`${action} placed`, async () => (await label(position)).includes(action));
  };
  /** In a list of actions: opens it, then the category, then picks. */
  const choose = async (list, category, name) => {
    await editor.getByRole('button', { name: list, exact: true }).click();
    const choices = editor.getByRole('listbox', { name: `Choix : ${list}` });
    const header = choices.getByRole('button', { name: category, exact: true });
    if ((await header.getAttribute('aria-expanded')) === 'false') await header.click();
    await choices.getByRole('option', { name, exact: true }).click();
    await choices.waitFor({ state: 'detached' });
  };
  const drag = async (from, to) => {
    await from.scrollIntoViewIfNeeded();
    const a = await from.boundingBox();
    const b = await to.boundingBox();
    await editor.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
    await editor.mouse.down();
    await editor.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 8 });
    await editor.mouse.up();
    await pause(100); // dnd-kit swallows clicks for 50 ms after a drop
  };
  const openDeck = async () => {
    const opened = session.context.waitForEvent('page');
    await editor.getByRole('button', { name: 'Afficher le deck' }).click();
    const deck = await opened;
    await deck.getByTestId('deck-grid').waitFor();
    return deck;
  };
  const step = (text) => session.log.push(`  ok  ${text}`);
  return { session, editor, home: session.home, label, palette, place, choose, drag, openDeck, step };
}

const outcome = (page, name, result) =>
  page.getByRole('button', { name }).locator(`[data-outcome="${result}"]`).waitFor();

/** Bundles the plugin made with the official SDK, and packs it like a published one. */
async function packSdkPlugin(home) {
  const folder = join(home, 'package');
  await cp(join(fixtures, 'com.test.sdk.sdPlugin'), join(folder, 'com.test.sdk.sdPlugin'), { recursive: true });
  await build({
    configFile: false,
    logLevel: 'error',
    ssr: { noExternal: true },
    build: {
      ssr: join(fixtures, 'sdk-plugin.mjs'),
      outDir: join(folder, 'com.test.sdk.sdPlugin'),
      emptyOutDir: false,
      rollupOptions: { output: { entryFileNames: 'plugin.mjs' } },
    },
  });
  const zip = join(home, 'test.zip');
  await promisify(execFile)('C:\\Windows\\System32\\tar.exe', ['-a', '-cf', zip, '-C', folder, 'com.test.sdk.sdPlugin']);
  await rename(zip, join(home, 'test.streamDeckPlugin'));
}

const isRunning = (pid) => {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
};

const scenarios = {
  async counter({ session, editor, place, openDeck, step }) {
    await place('0,0', 'Compteur');
    const deck = await openDeck();
    const key = deck.getByRole('button', { name: 'Compteur' });
    const shows = (text) => until(`counter shows ${text}`, async () => (await key.locator('[data-title]').innerText()) === text);
    await shows('0');
    await key.click();
    await key.click();
    await shows('2');
    assert.equal(await cell(editor, '0,0').innerText(), '2');
    step('plugin Node.js : compter les appuis avec setTitle');

    const inspector = editor.frameLocator('iframe');
    await inspector.getByLabel('Ajouter à chaque appui').fill('5');
    await pause(150);
    await key.click();
    await shows('7');
    await shot(editor, 'counter');
    await inspector.getByRole('button', { name: 'Remettre à zéro' }).click();
    await shows('0');
    await inspector.getByText('Compteur remis à zéro').waitFor();
    step('Property Inspector : réglages et messages dans les deux sens');

    const background = await inspector.locator('html').evaluate((html) => getComputedStyle(html).backgroundColor);
    assert.equal(background, 'rgb(26, 28, 31)');
    const frame = editor.frames().find((candidate) => candidate !== editor.mainFrame());
    const access = await frame.evaluate(async () => {
      if (!window.__TAURI_INTERNALS__) return 'no bridge';
      return window.__TAURI_INTERNALS__.invoke('get_state').then(() => 'ALLOWED', () => 'denied');
    });
    assert.notEqual(access, 'ALLOWED');
    session.errors = session.errors.filter((text) => !text.includes('ipc.localhost')); // caused by this very test
    step(`un Property Inspector n’accède pas à l’éditeur (${access})`);

    await key.click();
    await shows('5');
    await session.stop();
    await session.start();
    const after = tools(session);
    await until('count restored', async () => (await cell(after.editor, '0,0').innerText()) === '5');
    step('le compte est restauré après un redémarrage');
  },

  async discord({ session, editor, place, openDeck, step }) {
    const { discord } = session;
    /** Lamp and second line of a key. */
    const icon = (page, name) =>
      page.getByRole('button', { name }).locator('.cap').evaluate((cap) => `${cap.dataset.light} ${cap.querySelector('[data-status]')?.textContent}`);

    await place('0,0', 'Couper le micro');
    const deck = await openDeck();
    const away = await icon(deck, 'Couper le micro');
    await editor.getByRole('button', { name: 'Connecter Discord' }).click();
    const dialog = editor.getByRole('dialog', { name: 'Discord' });
    await shot(editor, 'discord-setup');
    await dialog.getByRole('textbox').fill('abc');
    await dialog.getByRole('button', { name: 'Connecter', exact: true }).click();
    await dialog.getByRole('alert').getByText('Identifiant du client').waitFor();
    await dialog.getByRole('textbox').fill(discord.clientId);
    await dialog.getByRole('button', { name: 'Connecter', exact: true }).click();
    await dialog.getByText('Connecté en tant que').waitFor();
    await dialog.getByRole('button', { name: 'Fermer' }).click();
    await until('icon lit', async () => (await icon(deck, 'Couper le micro')) !== away);
    step('se connecter à Discord');

    const open = await icon(deck, 'Couper le micro');
    await deck.getByRole('button', { name: 'Couper le micro' }).click();
    await until('muted in discord', () => discord.voice.mute);
    await until('icon follows', async () => (await icon(deck, 'Couper le micro')) !== open);
    discord.change({ mute: false });
    await until('icon follows discord itself', async () => (await icon(deck, 'Couper le micro')) === open);
    step('micro : l’icône suit Decklet et Discord');

    await place('1,0', 'Volume Discord');
    const volume = cell(editor, '1,0').locator('[data-status]');
    await until('volume shown', async () => (await volume.innerText()) === '80 %');
    await editor.getByLabel('De combien').fill('15');
    await deck.getByRole('button', { name: 'Volume Discord' }).click();
    await until('volume changed', async () => (await volume.innerText()) === '95 %');
    step('volume affiché et modifié');

    await place('2,0', 'Salon vocal');
    await editor.getByLabel('Serveur').selectOption({ label: 'Mon serveur' });
    await editor.getByRole('combobox', { name: 'Salon vocal' }).selectOption({ label: 'Général' });
    await until('channel name', async () => (await cell(editor, '2,0').locator('[data-title]').innerText()) === 'Général');
    await deck.getByRole('button', { name: 'Salon vocal' }).click();
    await until('joined', () => discord.channel === 'v1');

    await place('4,0', 'Volume d’une personne');
    await editor.getByRole('combobox', { name: 'Personne' }).selectOption({ label: 'Ana' });
    await editor.getByLabel('De combien').fill('40');
    await deck.getByRole('button', { name: 'Volume d’une personne' }).click();
    await until('person volume', async () => (await cell(editor, '4,0').locator('.cap-text').innerText()) === 'Ana\n140 %');
    assert.equal(discord.person.volume, 140);
    step('volume d’une personne');

    await place('0,2', 'Curseurs de volume');
    await editor.getByLabel('Curseur 1', { exact: true }).selectOption({ label: 'Ana' });
    const fader = deck.locator('[data-key="0,2"] .fader').first();
    await fader.getByText('140 %').waitFor();
    const track = await fader.locator('.fader-track').boundingBox();
    await deck.mouse.click(track.x + track.width / 2, track.y + track.height * 0.75);
    await until('slider reaches discord', () => Math.abs(discord.person.volume - 50) < 4);
    await fader.locator('.fader-label').click();
    await until('muted in discord', () => discord.person.mute);
    await fader.locator('.fader-label').click();
    await until('back', () => !discord.person.mute);
    await editor.getByLabel('Curseur 1', { exact: true }).selectOption({ label: 'La première personne du salon' });
    await fader.getByText('Ana').waitFor();
    await deck.mouse.click(track.x + track.width / 2, track.y + track.height * 0.25);
    await until('first person', () => Math.abs(discord.person.volume - 150) < 4);
    step('curseur pour le volume d’un ami');

    await place('0,1', 'Partager l’écran');
    const idle = await icon(deck, 'Partager l’écran');
    const shareKey = deck.getByRole('button', { name: 'Partager l’écran' });
    await shareKey.click();
    await until('discord asks', () => discord.isPickerOpen);
    discord.pick('Jeu 1');
    await until('icon lit', async () => (await icon(deck, 'Partager l’écran')) !== idle);
    await shareKey.click();
    await until('sharing stopped', () => !discord.sharing);
    step('partage d’écran : choisir dans Discord, puis arrêter');

    const screens = await editor.evaluate(() => window.__TAURI_INTERNALS__.invoke('screen_count'));
    const screen = Math.min(screens, 3);
    await editor.getByRole('button', { name: 'Écran', exact: true }).click();
    await editor.getByLabel('Écran à partager').selectOption(String(screen));
    await shareKey.getByText(`Écran ${screen}`).waitFor(); // the choice comes from the other window
    await shareKey.click();
    await until('screen chosen', () => discord.shared !== null, 10_000);
    assert.equal(discord.shared, `Écran ${screen}`);
    await editor.getByRole('status').getByText(`Partage de l’écran ${screen}`).waitFor();
    await shareKey.click();
    await until('sharing stopped', () => !discord.sharing);
    step(`partage direct de l’écran ${screen}, sans toucher à la souris`);

    await editor.getByRole('button', { name: 'Application', exact: true }).click();
    await editor.getByRole('button', { name: 'Tester' }).click();
    await until('application shared', () => typeof discord.shared === 'number');
    assert.notEqual(discord.shared, session.process.pid);
    step('partage de la dernière application, même avec Tester');

    await place('1,1', 'Soundboard');
    await editor.getByRole('combobox', { name: 'Son' }).selectOption({ label: '🦆 quack' });
    await editor.getByRole('button', { name: 'Tester' }).click();
    await until('sound played', () => discord.sounds.includes('s1'));
    step('soundboard');
    await pause(1600); // the check marks fade
    await shot(editor, 'discord');
    await deck.getByRole('button', { name: 'Salon vocal' }).click();
    await until('left', () => discord.channel === null);
    step('rejoindre puis quitter un salon');

    await place('3,0', 'Périphérique audio');
    await editor.getByRole('combobox', { name: 'Périphérique' }).selectOption({ label: 'Casque' });
    await editor.getByRole('button', { name: 'Tester' }).click();
    await until('device chosen', () => discord.voice.output.device_id === 'headset');
    step('changer de périphérique');

    await session.stop();
    await session.start();
    await until('muted icon after restart', async () => {
      const image = cell(session.editor, '1,0').locator('[data-status]');
      return (await image.innerText({ timeout: 200 }).catch(() => '')) === '95 %';
    });
    assert.equal(discord.questions, 1);
    step('reconnexion sans rien redemander');
  },

  async plugins({ session, editor, home, place, openDeck, step }) {
    const title = (position) => cell(editor, position).locator('[data-title]').innerText({ timeout: 200 }).catch(() => '');
    const status = (name) => editor.getByRole('dialog', { name: 'Plugins' }).getByRole('listitem').filter({ hasText: name });

    await packSdkPlugin(home);
    await editor.getByRole('button', { name: 'Plugins' }).click();
    await editor.getByRole('button', { name: 'Installer un plugin' }).click();
    await editor.getByText('« SDK officiel » est installé.').waitFor();
    await status('SDK officiel').getByText('En marche').waitFor();
    await status('Page HTML').getByText('En marche').waitFor({ timeout: 10_000 });
    await shot(editor, 'plugins');
    await editor.getByRole('button', { name: 'Fermer' }).click();
    step('installer un paquet .streamDeckPlugin');

    await place('0,0', 'Bascule SDK');
    const deck = await openDeck();
    const key = deck.getByRole('button', { name: 'Bascule SDK' });
    await until('default title', async () => (await title('0,0')) === 'off');
    await key.click();
    await outcome(deck, 'Bascule SDK', 'ok');
    await until('first press', async () => (await title('0,0')) === '1/1');
    await key.click();
    await until('second press', async () => (await title('0,0')) === '2/2');
    step('SDK officiel : réglages, réglages globaux, titre, showOk');

    const inspector = editor.frameLocator('iframe');
    await inspector.getByRole('button', { name: 'ping' }).click();
    await inspector.getByText('été').waitFor();
    step('SDK officiel : dialogue avec le Property Inspector');

    await place('1,0', 'Bonjour HTML');
    await deck.getByRole('button', { name: 'Bonjour HTML' }).click();
    await until('html plugin answered', async () => (await title('1,0')) === 'html fr');
    await cell(editor, '1,0').locator('img').waitFor();
    step('ancien plugin HTML');

    await place('2,0', 'Plantage SDK');
    await until('crash key ready', async () => (await title('2,0')) === 'prêt');
    const plugin = join(home, 'plugins', 'com.test.sdk.sdPlugin');
    const firstPid = Number(await readFile(join(plugin, 'pid.txt'), 'utf8'));
    await deck.getByRole('button', { name: 'Plantage SDK' }).click();
    await until('restarted', async () => Number(await readFile(join(plugin, 'pid.txt'), 'utf8')) !== firstPid);
    await key.click();
    await until('works again', async () => (await title('0,0')) === '3/3');
    session.errors = session.errors.filter((text) => !text.includes('plugin com.test.sdk ended')); // caused on purpose
    step('un plugin planté est relancé, sans perdre ses réglages');

    const pid = Number(await readFile(join(plugin, 'pid.txt'), 'utf8'));
    assert.ok(isRunning(pid));
    await session.stop();
    await until('plugin stopped with the app', () => !isRunning(pid));
    step('fermer l’application arrête les plugins');
  },

  async edition({ editor, home, label, palette, place, drag, step }) {
    await drag(palette('Lancer une application'), cell(editor, '0,0'));
    await until('action placed', async () => (await label('0,0')).startsWith('Lancer'));
    step('glisser une action sur une case');

    await editor.getByLabel('Titre').fill('Mon script');
    await editor.getByLabel('Emoji').fill('🎬');
    await until('title shown', async () => (await label('0,0')).startsWith('Mon script'));
    await until('icon shown', async () => (await cell(editor, '0,0').innerText()).includes('🎬'));
    step('modifier le titre et l’icône');

    const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC';
    await writeFile(join(home, 'icon.png'), Buffer.from(png, 'base64'));
    await editor.getByRole('button', { name: 'Image du PC' }).click();
    await until('image loaded', () =>
      cell(editor, '0,0').locator('img').evaluate((img) => img.naturalWidth > 0, null, { timeout: 200 }).catch(() => false));
    step('choisir une image locale');

    await drag(cell(editor, '0,0'), cell(editor, '3,1'));
    await until('key moved', async () => (await label('3,1')).startsWith('Mon script') && (await label('0,0')).startsWith('Case vide'));
    await place('1,0', 'Ouvrir une URL');
    await drag(cell(editor, '1,0'), cell(editor, '3,1'));
    await until('keys swapped', async () => (await label('1,0')).startsWith('Mon script') && (await label('3,1')).startsWith('Ouvrir'));
    step('déplacer et échanger des touches');

    await cell(editor, '3,1').click();
    await editor.getByLabel('Adresse').fill('javascript:alert(1)');
    await editor.getByRole('button', { name: 'Tester' }).click();
    await editor.getByRole('status').getByText('pas accepté').waitFor();
    step('adresse dangereuse refusée, avec explication');

    await place('0,1', 'Raccourci / texte');
    await editor.getByRole('button', { name: 'Raccourci', exact: true }).last().click();
    await editor.keyboard.press('Control+Shift+KeyM');
    await editor.getByText('Ctrl + Maj + M').waitFor();
    await shot(editor, 'shortcut');
    step('enregistrer un raccourci');
  },

  async sound({ editor, place, openDeck, step }) {
    await place('0,0', 'Curseurs de volume');
    await place('2,0', 'Musique en cours');
    await place('4,0', 'État du PC');
    await place('2,1', 'Volume');
    await editor.getByLabel('De combien').fill('20');
    await place('3,1', 'Commande de musique');
    await editor.getByRole('button', { name: 'Suivant', exact: true }).click();
    await place('4,1', 'Sortie audio');
    // Set before Windows gave this device another id and another number.
    await editor.evaluate(async () => {
      const call = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args);
      const settings = { side: 'output', deviceId: 'gone', deviceName: 'Haut-parleurs (2- Petit ampli)', otherId: '', otherName: '' };
      await call('dispatch', { command: { type: 'key.update', pageId: (await call('get_state')).activePageId, position: '4,1', patch: { settings } } });
    });
    await cell(editor, '4,1').getByText('Utilisé').waitFor();
    await cell(editor, '3,1').click();
    await cell(editor, '4,1').click();
    const output = editor.getByRole('combobox', { name: /^Sortie/ });
    await until('same device in the form', async () => (await output.evaluate((select) => select.selectedOptions[0].textContent)) === 'Haut-parleurs (4- Petit ampli)');
    await editor.getByLabel('Revenir à').selectOption({ label: 'Casque (Sans fil)' });
    await cell(editor, '4,1').getByText('Petit ampli').waitFor();
    const deck = await openDeck();
    const key = (position) => deck.locator(`[data-key="${position}"]`);
    const values = () => key('0,0').locator('.fader-value').allInnerTexts();
    await until('levels', async () => (await values()).join() === '72 %,80 %,50 %');
    step('trois curseurs : PC, jeu au premier plan, Discord');

    const cap = await key('0,0').locator('.fader-cap').nth(2).boundingBox();
    const track = await key('0,0').locator('.fader-track').nth(2).boundingBox();
    const [x, y] = [cap.x + cap.width / 2, cap.y + cap.height / 2];
    await deck.mouse.move(x, y + 8); // not quite in the middle: nothing may jump
    await deck.mouse.down();
    await pause(150);
    assert.equal((await values())[2], '50 %');
    await deck.mouse.move(x + 60, y + 8 - track.height * 0.2, { steps: 5 });
    await until('slider moved', async () => (await values())[2] === '70 %');
    await deck.mouse.up();
    await pause(900); // the finger no longer decides
    const level = await key('0,0').locator('.fader').nth(2).evaluate((fader) => [getComputedStyle(fader).getPropertyValue('--level'), fader.dataset.held]);
    assert.ok(Math.abs(level[0] - 0.7) < 0.01 && level[1] === undefined, String(level));
    assert.deepEqual((await values()).slice(0, 2), ['72 %', '80 %']);
    await key('0,0').locator('.fader-label').first().click();
    await until('muted', async () => (await values())[0] === 'Coupé');
    await shot(deck, 'sound-deck');
    await shot(editor, 'sound');
    await key('0,0').locator('.fader-label').first().click();
    await until('sound again', async () => (await values())[0] === '72 %');
    step('glisser un curseur, couper et remettre le son');

    await key('2,1').click();
    await key('2,1').getByText('92 %').waitFor();
    assert.equal((await values())[0], '92 %');
    await key('4,1').click();
    await key('4,1').getByText('Sans fil').waitFor();
    step('volume par étapes, changer de sortie audio');

    await key('2,0').getByText('Premier titre').waitFor();
    await key('2,0').locator('img').waitFor();
    await key('2,0').click();
    await key('2,0').locator('[data-playing="false"]').waitFor();
    await key('3,1').click();
    await key('2,0').getByText('Un deuxième titre').waitFor();
    await key('4,0').getByText('88 %').waitFor();
    step('musique : pause, suivant, pochette ; état du PC');

    await cell(editor, '2,1').click();
    await editor.getByRole('button', { name: 'Supprimer la touche' }).click();
    await cell(editor, '3,1').click();
    await editor.getByRole('button', { name: 'Supprimer la touche' }).click();
    await cell(editor, '2,0').click();
    await editor.getByRole('button', { name: '2 sur 2' }).click();
    await key('2,0').locator('[data-shape="large"]').waitFor();
    await key('2,0').locator('[data-command="previous"]').click();
    await key('2,0').getByText('Premier titre').waitFor();
    assert.equal(await key('2,0').locator('.panel').getAttribute('data-playing'), 'false', 'the button acts instead of the key');
    await shot(deck, 'sound-tall');
    step('grande touche de musique : bouton précédent');
  },

  async sensors({ session, editor, home, place, openDeck, step }) {
    await place('0,0', 'État du PC');
    const kind = (name) => editor.getByRole('group', { name: 'À afficher' }).getByRole('button', { name, exact: true });
    await kind('Tableau').click();
    const page = await editor.evaluate(async () => (await window.__TAURI_INTERNALS__.invoke('get_state')).activePageId);
    const resize = (position, columns, rows) =>
      editor.evaluate((command) => window.__TAURI_INTERNALS__.invoke('dispatch', { command }), { type: 'key.resize', pageId: page, position, columns, rows });
    await resize('0,0', 4, 3);
    const deck = await openDeck();
    const board = deck.locator('[data-key="0,0"] .board');
    await board.getByText('à activer').waitFor();
    await board.getByRole('img', { name: 'Charge GPU : 88 %' }).waitFor();
    assert.deepEqual(await board.locator('.board-heat').allInnerTexts(), ['–°C', '64°C']);
    step('tableau de bord, sans la température du processeur');

    const access = editor.getByRole('region', { name: 'Température du processeur' });
    await access.getByRole('button', { name: 'Activer' }).click();
    await board.locator('.board-heat').first().getByText('55').waitFor();
    await board.getByText('90 W').waitFor();
    await access.getByText('Lues par Decklet').waitFor();
    await shot(editor, 'processor');
    await access.getByRole('button', { name: 'Arrêter' }).click();
    await board.getByText('à activer').waitFor();
    step('température du processeur sans HWiNFO : activer, arrêter');

    await writeFile(join(home, 'hwinfo'), '');
    await board.locator('.board-heat').first().getByText('57').waitFor();
    await board.getByText('à activer').waitFor({ state: 'detached' });
    const [outside, inside] = [await deck.locator('[data-key="0,0"]').boundingBox(), await board.locator('.meter').first().boundingBox()];
    assert.ok(inside.width > outside.width * 0.3 && inside.y > outside.y, 'a large meter');
    await shot(deck, 'board');
    step('tableau de bord, avec la température de HWiNFO');

    await place('4,0', 'État du PC');
    await kind('Un capteur').click();
    await editor.getByLabel('Chercher un capteur').fill('ventil');
    const list = editor.getByRole('listbox', { name: 'Capteurs' });
    await list.getByRole('option', { name: /Ventilateur 1/ }).click();
    await editor.getByText('HWiNFO partage tous ses capteurs').waitFor();
    const key = deck.locator('[data-key="4,0"]');
    await key.getByText('980 tr/min').waitFor();
    await key.getByText('Ventilateur 1').waitFor();
    await shot(editor, 'sensors');
    await rm(join(home, 'hwinfo'));
    await key.getByText('–', { exact: true }).waitFor();
    await key.getByText('Ventilateur 1').waitFor();
    step('n’importe quel capteur de HWiNFO, avec la recherche');
  },

  async advanced({ session, editor, home, label, place, choose, openDeck, step }) {
    const page = (n) => editor.getByRole('navigation').getByRole('button', { name: `Page ${n}`, exact: true });
    await place('0,0', 'Curseurs de volume');
    await place('2,0', 'Volume');
    await editor.getByLabel('De combien').fill('10');
    await editor.getByRole('button', { name: 'Double appui' }).click();
    await choose('Action du double appui', 'Son et musique', 'Volume');
    await editor.getByRole('button', { name: 'Mettre à', exact: true }).click();
    await editor.getByLabel('Volume (%)').fill('20');
    await editor.getByRole('button', { name: 'Appui long' }).click();
    await choose('Action de l’appui long', 'Son et musique', 'Volume');
    await editor.getByRole('button', { name: 'Couper', exact: true }).click();
    await shot(editor, 'gestures');
    const deck = await openDeck();
    // Only the page shown: a pinned key is on the next one too.
    const key = (position) => deck.getByTestId('deck-grid').locator(`[data-key="${position}"]`);
    const master = key('0,0').locator('.fader-value').first();
    await master.getByText('72 %').waitFor();
    await key('2,0').click();
    await master.getByText('82 %').waitFor();
    await key('2,0').click();
    await pause(60);
    await key('2,0').click();
    await master.getByText('20 %').waitFor();
    await key('2,0').click({ delay: 650 });
    await master.getByText('Coupé').waitFor();
    await key('2,0').click({ delay: 650 });
    await master.getByText('20 %').waitFor();
    step('appui, double appui et appui long sur une même touche');

    await place('3,0', 'Multi-action');
    for (const amount of ['30', '45']) {
      await choose('Ajouter une action', 'Son et musique', 'Volume');
      await editor.getByRole('button', { name: 'Mettre à', exact: true }).click();
      await editor.getByLabel('Volume (%)').fill(amount);
    }
    await editor.getByRole('button', { name: 'Monter l’action 2' }).click();
    await shot(editor, 'multi');
    await key('3,0').click();
    await outcome(deck, 'Multi-action', 'ok');
    await master.getByText('30 %').waitFor();
    step('multi-action : deux actions, dans l’ordre choisi');

    await place('4,0', 'Minuteur');
    await editor.getByLabel('Minutes').fill('0');
    await editor.getByLabel('Secondes').fill('2');
    await key('4,0').getByText('0:02').waitFor();
    await key('4,0').click();
    await key('4,0').locator('[data-ringing="true"]').waitFor();
    await key('4,0').getByText('Terminé').waitFor();
    await key('4,0').click();
    await key('4,0').getByText('0:02').waitFor();
    step('minuteur : lancer, sonner, arrêter');

    await cell(editor, '4,0').click();
    await editor.keyboard.press('Control+c');
    await cell(editor, '4,1').click();
    await editor.keyboard.press('Control+v');
    await until('pasted', async () => (await label('4,1')).startsWith('Minuteur'));
    await editor.keyboard.press('Control+z');
    await until('undone', async () => (await label('4,1')).startsWith('Case vide'));
    await editor.keyboard.press('Control+y');
    await until('redone', async () => (await label('4,1')).startsWith('Minuteur'));
    await editor.getByLabel('Titre').fill('Pâtes');
    await cell(editor, '4,1').getByText('Pâtes').waitFor();
    await editor.getByRole('button', { name: 'Annuler la dernière modification' }).click();
    await until('form follows', async () => (await editor.getByLabel('Titre').inputValue()) === '');
    step('copier, coller, annuler, rétablir');

    await editor.getByLabel('Ajouter une page').click();
    await page(1).click();
    await cell(editor, '4,1').click({ button: 'right' });
    await shot(editor, 'menu');
    await editor.getByRole('menuitem', { name: 'Épingler' }).click();
    await page(2).click();
    await until('pinned', async () => (await label('4,1')).startsWith('Minuteur'));
    await key('4,1').getByText('0:02').waitFor();
    step('touche épinglée sur toutes les pages');

    // Two folders deep would be too long to click: the format is tested in Rust, here the way in.
    const profile = join(home, 'made', 'Profiles', '7A0B.sdProfile');
    const id = '11111111-2222-3333-4444-555555555555';
    await mkdir(join(profile, 'Profiles', id), { recursive: true });
    await writeFile(join(profile, 'manifest.json'), JSON.stringify({ Name: 'Mes raccourcis', Pages: { Pages: [id] }, Version: '3.0' }));
    const keys = {
      '0,0': { UUID: 'com.elgato.streamdeck.system.website', Settings: { path: 'https://exemple.fr' }, States: [{ Title: 'Exemple' }] },
      '1,0': { UUID: 'com.inconnu.action', Name: 'Mystère', Settings: {}, States: [{}] },
    };
    await writeFile(join(profile, 'Profiles', id, 'manifest.json'), JSON.stringify({ Controllers: [{ Actions: keys, Type: 'Keypad' }] }));
    const zip = join(home, 'import.zip');
    await promisify(execFile)('C:\\Windows\\System32\\tar.exe', ['-a', '-cf', zip, '-C', join(home, 'made'), 'Profiles']);
    await rename(zip, join(home, 'import.streamDeckProfile'));
    await editor.getByRole('button', { name: 'Importer', exact: true }).first().click();
    await editor.getByRole('button', { name: 'Choisir un fichier…' }).click();
    const dialog = editor.getByRole('dialog', { name: 'Importer' });
    await dialog.getByText('Profil « Mes raccourcis » importé : 2 touches.').waitFor();
    await dialog.getByText('Mystère').waitFor();
    await shot(editor, 'import');
    await dialog.getByRole('button', { name: 'Fermer' }).click();
    await until('imported', async () => (await label('0,0')).startsWith('Exemple'));
    step('importer un profil Elgato');

    await editor.keyboard.press('Escape');
    await shot(editor, 'profile-apps');
    // The list of open programs is the one of this PC: the rule is added by the core.
    await editor.evaluate(() => window.__TAURI_INTERNALS__.invoke('dispatch', { command: { type: 'profile.setApps', apps: [{ app: 'Jeu.exe', name: 'Un jeu', whileOpen: false }] } }));
    await editor.getByText('Un jeu', { exact: true }).waitFor();
    await editor.getByLabel('Profil', { exact: true }).selectOption({ label: 'Par défaut' });
    const shown = () => editor.getByLabel('Profil', { exact: true }).evaluate((select) => select.selectedOptions[0].textContent);
    const programs = (front) => writeFile(join(home, 'programs.txt'), front);
    await programs('explorer.exe');
    await until('default', async () => (await shown()) === 'Par défaut');
    await pause(1000);
    await programs('JEU.EXE');
    await until('profile of the game', async () => (await shown()) === 'Mes raccourcis');
    await programs('explorer.exe');
    await until('back after the game', async () => (await shown()) === 'Par défaut');
    step('le profil suit le jeu, puis revient');

    await editor.getByLabel('Profil', { exact: true }).selectOption({ label: 'Mes raccourcis' });
    await editor.getByLabel('Ajouter une page').click();
    await editor.getByLabel('Page à montrer avec Un jeu').selectOption({ label: 'Page 2' });
    await page(1).click();
    await editor.getByLabel('Profil', { exact: true }).selectOption({ label: 'Par défaut' });
    await programs('Jeu.exe');
    await until('page of the game', () => page(2).getAttribute('aria-current').then(Boolean, () => false));
    step('chaque application a sa page');
  },

  async icons({ session, editor, home, label, place, openDeck, step }) {
    const results = editor.getByRole('group', { name: 'Icônes trouvées' });
    const search = (text) => editor.getByLabel('Chercher une icône').fill(text);
    /** A mask that cannot be read is drawn as nothing, without any error. */
    const loads = (page, locator) =>
      locator.evaluate((ink) => {
        const url = ink.style.getPropertyValue('--shape').slice(5, -2);
        return new Promise((done) => Object.assign(new Image(), { crossOrigin: 'anonymous', onload: () => done(true), onerror: () => done(false), src: url }));
      });

    await place('0,0', 'Raccourci / texte');
    await search('micro');
    await results.getByRole('button', { name: 'mic', exact: true }).click();
    const key = cell(editor, '0,0').locator('.ink');
    await key.waitFor();
    assert.ok(await loads(editor, key));
    const deck = await openDeck();
    const onDeck = deck.locator('[data-key="0,0"] .ink');
    await onDeck.waitFor();
    assert.ok(await loads(deck, onDeck));
    step('chercher « micro » et mettre le dessin sur une touche');

    await search('discord');
    await results.getByRole('button', { name: 'Discord', exact: true }).click();
    await editor.getByRole('button', { name: 'Prendre la couleur du logo' }).click();
    await until('brand colour', async () =>
      (await cell(editor, '0,0').locator('.cap').evaluate((cap) => cap.style.getPropertyValue('--cap'))) === '#5865f2');
    step('logo, avec la couleur de la marque');

    // Like a pack of the marketplace, in a folder of the user.
    const pack = join(home, 'pack', 'com.test.icons.sdIconPack');
    await mkdir(join(pack, 'icons'), { recursive: true });
    await writeFile(join(pack, 'manifest.json'), JSON.stringify({ Name: 'Pack de test' }));
    await writeFile(join(pack, 'icons.json'), JSON.stringify([{ path: 'a.png', name: 'Eagle Bomb', tags: ['war'] }]));
    await writeFile(join(pack, 'icons', 'a.png'), Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC', 'base64'));
    await mkdir(join(home, 'icons'));
    const zip = join(home, 'icons', 'pack.zip');
    await promisify(execFile)('C:\\Windows\\System32\\tar.exe', ['-a', '-cf', zip, '-C', join(home, 'pack'), 'com.test.icons.sdIconPack']);
    await rename(zip, join(home, 'icons', 'test.streamDeckIconPack'));
    await search('');
    await editor.getByRole('button', { name: 'Mes packs' }).click();
    await editor.getByRole('button', { name: 'Ajouter un dossier d’icônes' }).click();
    await search('aigle');
    await results.getByRole('button', { name: 'Eagle Bomb' }).click();
    await cell(editor, '0,0').locator('.cap-screen img').waitFor();
    await editor.getByRole('button', { name: 'Tout', exact: true }).click();
    await search('');
    await shot(editor, 'icons');
    step('pack de l’utilisateur : trouver « aigle » et l’utiliser');

    await cp('C:\\Windows\\regedit.exe', join(home, 'program.exe'));
    await place('1,0', 'Lancer une application');
    await editor.getByRole('button', { name: 'Parcourir' }).click();
    await cell(editor, '1,0').locator('.cap-cutout').waitFor();
    step('une touche prend l’icône de son programme');

    await editor.getByLabel('Ajouter une page').click();
    await until('page 2', async () => (await label('0,0')).startsWith('Case vide'));
    await editor.getByLabel('Nom de la page').fill('Jeux');
    await search('manette');
    await results.getByRole('button').first().click();
    const mark = deck.getByRole('button', { name: 'Jeux' }).locator('.ink');
    await mark.waitFor();
    assert.ok(await loads(deck, mark));
    await shot(deck, 'icons-deck');
    step('nom et icône d’une page, visibles sur le deck');
  },

  async deck({ session, editor, label, place, openDeck, step }) {
    await place('1,0', 'Changer de page');
    await editor.getByLabel('Titre').fill('Suivante');
    await until('title', async () => (await label('1,0')).startsWith('Suivante'));
    const deck = await openDeck();
    const access = await deck.evaluate(async () => {
      if (!window.__TAURI_INTERNALS__) return 'no bridge';
      return window.__TAURI_INTERNALS__.invoke('get_state').then(() => 'ALLOWED', () => 'denied');
    });
    assert.notEqual(access, 'ALLOWED');
    session.errors = session.errors.filter((text) => !text.includes('ipc.localhost')); // caused by this very test
    step(`le deck virtuel n’accède pas aux commandes de l’éditeur (${access})`);

    const key = deck.getByRole('button', { name: /Suivante/ });
    await editor.getByLabel('Ajouter une page').click();
    await until('page 2 on deck', () => isOnPage(deck, 'Page 2'));
    await deck.getByRole('button', { name: 'Page 1' }).click();
    await key.hover();
    await deck.mouse.down();
    await until('page 2 in editor', async () => (await label('1,0')).startsWith('Case vide'));
    await deck.mouse.up();
    step('changer de page depuis une touche');

    await editor.getByRole('button', { name: 'Page 1' }).click();
    await place('0,0', 'Ouvrir un dossier');
    await editor.getByLabel('Nom du dossier').fill('Lumières');
    await deck.getByRole('button', { name: 'Ouvrir un dossier' }).click();
    await until('folder opened', async () => (await label('0,0')).startsWith('Retour'));
    await editor.getByRole('navigation').getByRole('button', { name: 'Lumières' }).waitFor();
    await shot(editor, 'folder');
    await shot(deck, 'deck-folder');
    await place('2,2', 'Requête HTTP');
    await deck.getByRole('button', { name: 'Retour', exact: true }).click();
    await until('back to page 1', async () => (await label('0,0')).startsWith('Ouvrir un dossier'));
    step('ouvrir un dossier et en revenir');

    await cell(editor, '0,0').click();
    await editor.keyboard.press('Delete');
    await editor.getByRole('button', { name: 'Annuler', exact: true }).click();
    assert.match(await label('0,0'), /dossier/);
    await editor.keyboard.press('Escape');
    await cell(editor, '0,0').click();
    await editor.keyboard.press('Delete');
    await editor.getByRole('button', { name: 'Supprimer le dossier' }).click();
    await until('folder deleted', async () => (await label('0,0')).startsWith('Case vide'));
    step('confirmation avant de supprimer un dossier rempli');
  },

  /** Real Windows touches: the cursor and the active window must not notice them. */
  async touch({ session, editor, label, place, openDeck, step }) {
    await place('0,0', 'Ouvrir une URL');
    await place('4,2', 'Requête HTTP');
    await editor.getByLabel('Ajouter une page').click();
    await editor.getByRole('button', { name: 'Page 1' }).click();
    await until('page 1', async () => (await label('0,0')).startsWith('Ouvrir'));
    const deck = await openDeck();
    const { screens } = await editor.evaluate(() => window.__TAURI_INTERNALS__.invoke('get_preferences'));
    const screen = screens.find((candidate) => !candidate.isTouch && !candidate.isPrimary) ?? screens[0];
    const process = String(session.process.pid);
    await powershell('touch.ps1', ['-WindowProcess', process, '-MoveTo', `${screen.x + 80},${screen.y + 80},720,520`]);
    await deck.evaluate(() => {
      window.seen = [];
      const note = (event) => window.seen.push(`${event.type} ${event.pointerType} ${event.target.closest('[data-key]')?.dataset.key ?? ''}`.trim());
      for (const type of ['pointerdown', 'pointerup', 'pointercancel', 'contextmenu']) addEventListener(type, note, true);
    });
    const locate = () => powershell('touch.ps1', ['-WindowProcess', process, '-Origin']).then(({ stdout }) => JSON.parse(stdout));
    let origin = await locate();
    const at = async (locator) => {
      const box = await locator.boundingBox();
      const scale = await deck.evaluate(() => devicePixelRatio);
      return [box.x + box.width / 2, box.y + box.height / 2].map((value, i) => Math.round(value * scale) + origin[i]);
    };
    const touch = async (...fingers) => {
      const gestures = fingers.flatMap((points, i) => [i ? '-Gesture2' : '-Gesture', points.map((point) => point.join(',')).join(';')]);
      const { stdout } = await powershell('touch.ps1', ['-WindowProcess', process, ...gestures]);
      const [result] = JSON.parse(stdout);
      assert.equal(result.cursorAtTouch, false, 'the mouse cursor went under the finger');
      assert.equal(result.focusKept, true, 'the active window changed');
      return deck.evaluate(() => window.seen.splice(0));
    };
    const first = await at(deck.locator('[data-key="0,0"]'));
    const last = await at(deck.locator('[data-key="4,2"]'));

    assert.deepEqual(await touch([first]), ['pointerdown touch 0,0', 'pointerup touch']);
    await outcome(deck, 'Ouvrir une URL', 'alert');
    step('un doigt appuie sur une touche, sans bouger la souris ni changer de fenêtre');

    assert.deepEqual(await touch([last, [...last, 900]]), ['pointerdown touch 4,2', 'pointerup touch']);
    step('un appui long n’ouvre aucun menu');

    const both = await touch([first, [...first, 200]], [last, [...last, 200]]);
    assert.deepEqual(both.toSorted(), ['pointerdown touch 0,0', 'pointerdown touch 4,2', 'pointerup touch', 'pointerup touch']);
    step('deux doigts, deux touches');

    await place('0,1', 'Curseurs de volume');
    const fader = deck.locator('.fader').first();
    const level = () => fader.evaluate((element) => Number(getComputedStyle(element).getPropertyValue('--level')));
    await until('slider drawn', async () => (await level()) > 0.7);
    const start = await at(deck.locator('.fader-cap').first());
    const { height } = await deck.locator('.fader-track').first().boundingBox();
    const scale = await deck.evaluate(() => devicePixelRatio);
    await touch([start, [start[0] + 90, start[1] + Math.round(height * scale * 0.5), 200]]);
    assert.ok(Math.abs((await level()) - 0.22) < 0.04, `level ${await level()}`);
    assert.ok(await isOnPage(deck, 'Page 1'), 'moving a slider must not change page');
    step('glisser un curseur au doigt, sans changer de page');

    await pause(1600); // the previous outcomes fade
    await touch([last, [last[0] - 300, last[1], 120]]);
    await until('page 2', () => isOnPage(deck, 'Page 2'));
    await until('page 2 in the editor', async () => (await label('0,0')).startsWith('Case vide'));
    assert.equal(await deck.locator('[data-outcome]').count(), 0, 'the swipe must not press a key');
    step('glisser change de page, sans appuyer sur la touche de départ');

    await editor.evaluate((id) => window.__TAURI_INTERNALS__.invoke('change_preference', { change: { type: 'deckScreen', value: id } }), screen.id);
    await until('full screen', () => deck.evaluate((width) => innerWidth * devicePixelRatio >= width - 2, screen.width));
    await pause(300);
    origin = await locate();
    assert.deepEqual(origin, [screen.x, screen.y]);
    const middle = [screen.x + screen.width / 2, screen.y + screen.height / 3].map(Math.round);
    await touch([middle, [middle[0] + 500, middle[1], 150]]);
    await until('page 1 again', () => isOnPage(deck, 'Page 1'));
    const key = await at(deck.locator('[data-key="0,0"]'));
    assert.deepEqual(await touch([key]), ['pointerdown touch 0,0', 'pointerup touch']);
    await touch([await at(deck.getByRole('button', { name: 'Page 2' }))]);
    await until('page 2 from the rail', () => isOnPage(deck, 'Page 2'));
    step('mêmes gestes en plein écran, et pages au doigt');
  },

  async window({ session, editor, place, openDeck, step }) {
    await place('0,0', 'Ouvrir une URL');
    const deck = await openDeck();
    const size = () => deck.evaluate(() => [innerWidth, innerHeight]);
    const small = await size();
    await editor.getByRole('button', { name: 'Réglages' }).click();
    const dialog = editor.getByRole('dialog', { name: 'Réglages' });
    const { screens } = await editor.evaluate(() => window.__TAURI_INTERNALS__.invoke('get_preferences'));
    // Not the touch screen: the user may be using a deck there.
    const screen = screens.find((candidate) => !candidate.isTouch && !candidate.isPrimary) ?? screens[0];
    await shot(editor, 'settings');
    await dialog.getByLabel('Écran du deck').selectOption(screen.id);
    await until('deck fills the screen', async () => {
      const [width, height] = await size();
      const scale = await deck.evaluate(() => devicePixelRatio);
      return Math.abs(width * scale - screen.width) < 2 && Math.abs(height * scale - screen.height) < 2;
    });
    await shot(deck, 'deck-screen');
    step(`le deck remplit l’écran « ${screen.name} »`);

    await dialog.getByLabel('Garder Decklet près de l’horloge').uncheck();
    await session.stop(() => session.closeWindow('Decklet'));
    step('sans cette option, fermer l’éditeur quitte Decklet');
    await session.start();
    const isDeck = (page) => page.url().includes('token=');
    await until('deck shown again', () => session.context.pages().some(isDeck));
    const again = session.context.pages().find(isDeck);
    await until('same screen', async () => (await again.evaluate(() => innerWidth * devicePixelRatio)) >= screen.width - 2);
    step('le deck revient sur cet écran au démarrage');

    await session.editor.evaluate(() => window.__TAURI_INTERNALS__.invoke('change_preference', { change: { type: 'keepRunning', value: true } }));
    await session.closeWindow('Decklet');
    await until('editor closed', () => session.editor.isClosed());
    await pause(300);
    assert.equal(session.process.exitCode, null);
    await again.getByRole('button', { name: 'Ouvrir une URL' }).click();
    await outcome(again, 'Ouvrir une URL', 'alert'); // no address: the core answered
    step('fermer l’éditeur laisse le deck en marche');

    // Only the icon next to the clock can quit now, and a test cannot click it.
    await session.stop(() => promisify(execFile)('taskkill', ['/PID', String(session.process.pid), '/T', '/F']));
  },

  async frames({ session, editor, home, place, openDeck, step }) {
    await place('0,0', 'État du PC');
    await editor.getByLabel('Ajouter une page').click();
    const deck = await openDeck();
    await deck.setViewportSize({ width: 1024, height: 600 });
    const numbers = deck.locator('.rail-frames');
    assert.equal(await numbers.count(), 0, 'not asked for');
    const box = editor.getByRole('checkbox', { name: /Images par seconde/ });
    await editor.getByRole('button', { name: 'Réglages' }).click();
    await box.check();
    await numbers.waitFor();
    assert.deepEqual(await numbers.locator('b').allInnerTexts(), ['–', '–'], 'no game yet');
    await shot(editor, 'frames-setting');
    await editor.getByRole('dialog', { name: 'Réglages' }).getByRole('button', { name: 'Fermer' }).click();

    await writeFile(join(home, 'programs.txt'), 'Jeu.exe');
    await until('numbers of the game', async () => (await numbers.locator('b').allInnerTexts()).join() === '143,98');
    await deck.getByRole('button', { name: 'Page 1' }).click();
    await until('other page', () => isOnPage(deck, 'Page 1'));
    assert.deepEqual(await numbers.locator('b').allInnerTexts(), ['143', '98'], 'on every page');
    const [clock, frames] = [await deck.locator('.rail-clock').boundingBox(), await numbers.boundingBox()];
    assert.ok(frames.y > clock.y + clock.height, 'under the time');
    await shot(deck, 'frames');
    await writeFile(join(home, 'programs.txt'), 'explorer.exe');
    await until('the game is over', async () => (await numbers.locator('b').first().innerText()) === '–');
    step('images par seconde et 1 % low sous l’heure, sur toutes les pages');

    await editor.getByRole('button', { name: 'Réglages' }).click();
    await box.uncheck();
    await numbers.waitFor({ state: 'detached' });
    step('images par seconde : cacher');
  },

  async categories({ session, editor, label, place, choose, step }) {
    const column = () => session.editor.locator('aside').first();
    const header = (name) => column().getByRole('button', { name, exact: true });
    await header('Système').click();
    await column().getByRole('button', { name: 'Minuteur' }).waitFor({ state: 'detached' });
    await column().getByLabel('Chercher une action').fill('minut');
    await column().getByRole('button', { name: 'Minuteur' }).waitFor();
    await column().getByLabel('Chercher une action').fill('');
    await column().getByRole('button', { name: 'Minuteur' }).waitFor({ state: 'detached' });
    assert.deepEqual(await session.editor.evaluate(() => JSON.parse(localStorage.getItem('open-categories')).includes('Système')), false, 'remembered');
    await header('Système').click();
    step('catégories de la colonne : fermer, chercher, rouvrir');

    await place('0,0', 'Minuteur');
    await editor.getByRole('button', { name: 'Action', exact: true }).click();
    const choices = editor.getByRole('listbox', { name: 'Choix : Action' });
    assert.equal(await choices.getByRole('button', { name: 'Système' }).getAttribute('aria-expanded'), 'true', 'the category of the action');
    await choices.getByRole('button', { name: 'Discord' }).click();
    await choices.getByRole('option', { name: 'Caméra' }).waitFor();
    assert.equal(await choices.getByRole('option', { name: 'Minuteur' }).count(), 0, 'one category at a time');
    await shot(editor, 'categories');
    await editor.keyboard.press('Escape');
    await choices.waitFor({ state: 'detached' });
    await choose('Action', 'Son et musique', 'Sortie audio');
    await until('changed', async () => (await label('0,0')).startsWith('Sortie audio'));
    step('liste des actions : une catégorie ouverte à la fois');
  },

  async actions({ editor, home, place, openDeck, step }) {
    const requests = [];
    const server = createServer(async (request, response) => {
      let body = '';
      for await (const chunk of request) body += chunk;
      requests.push({ method: request.method, key: request.headers['x-key'], body });
      response.writeHead(request.url === '/broken' ? 500 : 200).end();
    }).listen(0, '127.0.0.1');
    await once(server, 'listening');
    const base = `http://127.0.0.1:${server.address().port}`;
    try {
      await place('0,0', 'Lancer une application');
      await editor.getByRole('button', { name: 'Commande', exact: true }).click();
      const file = join(home, 'un résultat.txt');
      await editor.getByRole('textbox', { name: 'Commande' }).fill(`echo bonjour> "${file}"`);

      await place('1,0', 'Requête HTTP');
      await editor.getByLabel('Méthode').selectOption('POST');
      await editor.getByLabel('Adresse').fill(`${base}/light`);
      await editor.getByLabel('En-têtes').fill('X-Key: secret');
      await editor.getByLabel('Contenu').fill('{"on":true}');
      await shot(editor, 'http');

      const deck = await openDeck();
      await deck.getByRole('button', { name: 'Lancer' }).click();
      await outcome(deck, 'Lancer', 'ok');
      assert.equal((await readFile(file, 'utf8')).trim(), 'bonjour');
      step('commande exécutée depuis le deck virtuel');

      await deck.getByRole('button', { name: 'Requête' }).click();
      await outcome(deck, 'Requête', 'ok');
      assert.deepEqual(requests, [{ method: 'POST', key: 'secret', body: '{"on":true}' }]);
      await editor.getByRole('status').getByText('200').waitFor();
      step('requête HTTP envoyée, résultat affiché');

      await editor.getByLabel('Adresse').fill(`${base}/broken`);
      await editor.getByRole('button', { name: 'Tester' }).click();
      await outcome(deck, 'Requête', 'alert');
      await editor.getByRole('status').getByText('500').waitFor();
      await shot(deck, 'deck-alert');
      step('échec signalé sur la touche');
    } finally {
      server.closeAllConnections();
      server.close();
    }
  },

  async storage(context) {
    const { session, editor, home, label, place, step } = context;
    await place('1,0', 'Lancer une application');
    await editor.getByLabel('Titre').fill('Mon script');
    await editor.getByLabel('Programme ou fichier').fill('C:\\outil.exe');
    await place('3,1', 'Ouvrir une URL');

    await editor.getByLabel('Colonnes').selectOption('8');
    await editor.getByLabel('Lignes').selectOption('4');
    await until('8x4 grid', async () => (await editor.locator('[data-position]').count()) === 32);
    step('grille 8×4');

    await cell(editor, '1,0').click();
    await editor.getByRole('button', { name: '2 sur 2' }).click();
    await until('large key', async () => (await editor.locator('[data-position]').count()) === 29);
    await editor.getByRole('button', { name: '3 sur 3' }).click(); // `3,1` is in the way
    await editor.getByRole('alert').getByText('Pas assez de place').waitFor();
    await shot(editor, 'large');
    step('touche de 2 × 2, refusée si elle en recouvre une autre');

    await cell(editor, '3,1').click();
    await editor.keyboard.press('Delete');
    await until('key deleted', async () => (await label('3,1')).startsWith('Case vide'));
    step('supprimer une touche au clavier');

    await editor.getByLabel('Nouveau profil').click();
    await editor.getByLabel('Nom du profil').fill('Jeux');
    await editor.keyboard.press('Enter');
    await until('new profile', async () => (await editor.locator('[data-position]').count()) === 15);
    await place('0,0', 'Changer de profil');
    await editor.getByLabel('Profil à afficher').selectOption({ label: 'Par défaut' });
    await editor.getByRole('button', { name: 'Tester' }).click();
    await until('first profile', async () => (await editor.locator('[data-position]').count()) === 29);
    step('créer un profil et en changer par une touche');

    const deck = await context.openDeck();
    await deck.getByRole('button', { name: 'Profils' }).click();
    await shot(deck, 'deck-profiles');
    await deck.getByRole('button', { name: 'Jeux' }).click();
    await until('second profile', async () => (await editor.locator('[data-position]').count()) === 15);
    await editor.getByLabel('Profil', { exact: true }).selectOption({ label: 'Par défaut' });
    step('changer de profil depuis le deck');

    await session.stop();
    await session.start();
    const after = tools(session);
    await until('restored', async () => (await after.label('1,0')).startsWith('Mon script'));
    await cell(after.editor, '1,0').click();
    assert.equal(await after.editor.getByLabel('Programme ou fichier').inputValue(), 'C:\\outil.exe');
    assert.equal((await readdir(join(home, 'config', 'profiles'))).length, 2);
    const settings = JSON.parse(await readFile(join(home, 'config', 'settings.json'), 'utf8'));
    assert.equal(settings.server.lanEnabled, false);
    step('tout est restauré après un redémarrage');
  },
};

async function run(name, scenario) {
  const session = new Session();
  if (name === 'discord') session.discord = await startFakeDiscord();
  const started = Date.now();
  try {
    await session.start();
    await scenario(tools(session));
    await session.stop(); // the last save happens while quitting
    assert.deepEqual(session.errors, [], 'errors in the app');
    return true;
  } catch (error) {
    if (session.editor) await shot(session.editor, `failure-${name}`)?.catch(() => {});
    session.log.push(`  FAILED  ${error.stack}`, `  app errors: ${JSON.stringify(session.errors, null, 2)}`);
    return false;
  } finally {
    await session.stop().catch(() => {});
    await session.discord?.close();
    await rm(session.home, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }).catch(() => {});
    console.log([`${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`, ...session.log].join('\n'));
  }
}

// `node smoke.mjs discord` runs only this one.
const only = process.argv.slice(2);
const chosen = Object.entries(scenarios).filter(([name]) => only.length === 0 || only.includes(name));
// These two need a screen and the active window for themselves: they come last, one after the other.
const isAlone = ([name]) => name === 'touch' || name === 'window';
const results = await Promise.all(chosen.filter((entry) => !isAlone(entry)).map((entry) => run(...entry)));
for (const entry of chosen.filter(isAlone)) results.push(await run(...entry));
process.exit(results.every(Boolean) ? 0 : 1);
