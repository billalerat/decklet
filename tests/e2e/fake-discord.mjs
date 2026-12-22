// A small Discord: same pipe protocol and login as the real app, without an account.
import { execFile, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer as createHttpServer } from 'node:http';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { promisify } from 'node:util';

const CLIENT_ID = '123456789012345678';

/** Edge starts again under another process: its profile is what identifies it. */
async function browserProcess(profile) {
  const query =
    `for ($i = 0; $i -lt 40; $i++) { $p = Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | ` +
    `Where-Object { $_.CommandLine -like '*${profile}*' -and $_.CommandLine -notlike '*--type=*' }; ` +
    `$w = $p | Where-Object { (Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).MainWindowHandle -ne 0 }; ` +
    `if ($w) { @($w)[0].ProcessId; exit }; Start-Sleep -Milliseconds 200 }; exit 1`;
  const { stdout } = await promisify(execFile)('powershell', ['-NoProfile', '-Command', query]);
  return Number(stdout.trim());
}

export async function startFakeDiscord() {
  const page = await readFile(join(import.meta.dirname, 'fake-picker.html'));
  const pipe = `decklet-e2e-${randomUUID()}-`;
  const clients = new Set();
  let challenge = '';
  let token = '';
  let scopes = [];
  const world = {
    pipe,
    clientId: CLIENT_ID,
    questions: 0,
    channel: null,
    sharing: false,
    /** What was shared last: a process, or a name in the sharing window. */
    shared: null,
    isPickerOpen: false,
    sounds: [],
    person: { user: { id: 'u1', username: 'ana' }, nick: 'Ana', volume: 100, mute: false },
    voice: {
      mute: false,
      deaf: false,
      mode: { type: 'VOICE_ACTIVITY' },
      input: { volume: 60, device_id: 'default', available_devices: [{ id: 'default', name: 'Par défaut' }] },
      output: {
        volume: 80,
        device_id: 'default',
        available_devices: [{ id: 'default', name: 'Par défaut' }, { id: 'headset', name: 'Casque' }],
      },
    },
    /** A change made in Discord itself. */
    change(settings) {
      for (const [name, value] of Object.entries(settings)) {
        if (typeof value === 'object') Object.assign(world.voice[name], value);
        else world.voice[name] = value;
      }
      emit('VOICE_SETTINGS_UPDATE', world.voice);
    },
  };

  const send = (socket, code, payload) => {
    const data = Buffer.from(JSON.stringify(payload));
    const head = Buffer.alloc(8);
    head.writeUInt32LE(code, 0);
    head.writeUInt32LE(data.length, 4);
    socket.write(Buffer.concat([head, data]));
  };
  const emit = (evt, data) => clients.forEach((socket) => send(socket, 1, { cmd: 'DISPATCH', evt, data }));

  const share = (what) => {
    Object.assign(world, { sharing: what !== null, shared: what, isPickerOpen: false });
    emit('SCREENSHARE_STATE_UPDATE', { active: world.sharing });
  };
  world.pick = share;

  const answer = (cmd, args) => {
    switch (cmd) {
      case 'AUTHORIZE':
        world.questions += 1;
        challenge = args.code_challenge;
        scopes = args.scopes;
        return { code: 'the-code' };
      case 'AUTHENTICATE':
        if (args.access_token !== token) throw Object.assign(new Error('Invalid token'), { code: 4009 });
        return { user: { id: 'me', username: 'testeur', global_name: 'Testeur' }, scopes };
      case 'GET_VOICE_SETTINGS':
        return world.voice;
      case 'SET_VOICE_SETTINGS':
        world.change(args);
        return world.voice;
      case 'GET_SELECTED_VOICE_CHANNEL':
        return world.channel && { id: world.channel, voice_states: [world.person] };
      case 'SELECT_VOICE_CHANNEL':
        world.channel = args.channel_id;
        emit('VOICE_CHANNEL_SELECT', { channel_id: world.channel });
        return null;
      case 'GET_GUILDS':
        return { guilds: [{ id: 'g1', name: 'Mon serveur' }] };
      case 'GET_CHANNELS':
        return { channels: [{ id: 't1', name: 'texte', type: 0 }, { id: 'v1', name: 'Général', type: 2 }] };
      case 'SET_USER_VOICE_SETTINGS':
        return Object.assign(world.person, args);
      case 'TOGGLE_SCREENSHARE':
        if (world.sharing) share(null);
        else if (args.pid) share(args.pid);
        else world.isPickerOpen = true;
        return null;
      case 'GET_SOUNDBOARD_SOUNDS':
        return [{ sound_id: 's1', name: 'quack', emoji_name: '🦆', guild_id: '0', available: true }];
      case 'PLAY_SOUNDBOARD_SOUND':
        world.sounds.push(args.sound_id);
        return null;
      default:
        return {};
    }
  };

  const server = createServer((socket) => {
    let buffer = Buffer.alloc(0);
    socket.on('error', () => {});
    socket.on('close', () => clients.delete(socket));
    socket.on('data', (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 8 && buffer.length >= 8 + buffer.readUInt32LE(4)) {
        const code = buffer.readUInt32LE(0);
        const end = 8 + buffer.readUInt32LE(4);
        const { cmd, args, nonce, client_id: id } = JSON.parse(buffer.subarray(8, end));
        buffer = buffer.subarray(end);
        if (code === 0) {
          if (id !== CLIENT_ID) return send(socket, 2, { code: 4000, message: 'Invalid Client ID' });
          clients.add(socket);
          send(socket, 1, { cmd: 'DISPATCH', evt: 'READY', data: {} });
          continue;
        }
        try {
          send(socket, 1, { cmd, nonce, data: answer(cmd, args) });
        } catch ({ code: error, message }) {
          send(socket, 1, { cmd, nonce, evt: 'ERROR', data: { code: error, message } });
        }
      }
    });
  }).listen(`\\\\.\\pipe\\${pipe}0`);

  const http = createHttpServer(async (request, response) => {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/') return response.setHeader('content-type', 'text/html; charset=utf-8').end(page);
    if (url.pathname === '/picker') return response.end(world.isPickerOpen ? 'open' : 'closed');
    if (url.pathname === '/pick') {
      share(url.searchParams.get('what').replace('\u00a0', ' '));
      return response.end();
    }
    let body = '';
    for await (const chunk of request) body += chunk;
    const form = new URLSearchParams(body);
    const proof = createHash('sha256').update(form.get('code_verifier') ?? '').digest('base64url');
    const isValid = form.get('grant_type') === 'refresh_token' || (form.get('code') === 'the-code' && proof === challenge);
    if (isValid) token = randomUUID();
    response.writeHead(isValid ? 200 : 400, { 'content-type': 'application/json' });
    response.end(JSON.stringify(isValid ? { access_token: token, refresh_token: 'r', expires_in: 604800 } : { error: 'invalid_grant' }));
  }).listen(0, '127.0.0.1');
  await Promise.all([once(server, 'listening'), once(http, 'listening')]);

  world.api = `http://127.0.0.1:${http.address().port}`;

  // A browser of its own: the app may only look into this process.
  const profile = await mkdtemp(join(tmpdir(), 'decklet-picker-'));
  const edge = join(process.env['ProgramFiles(x86)'], 'Microsoft/Edge/Application/msedge.exe');
  // Discord shows its buttons to accessibility tools by itself, Edge only when asked.
  // The window must also stay awake behind the others, or its buttons are never updated.
  const awake = ['--disable-backgrounding-occluded-windows', '--disable-features=CalculateNativeWinOcclusion'];
  const flags = [...awake, '--force-renderer-accessibility', '--no-first-run', '--no-default-browser-check', '--window-size=460,320', '--window-position=20,20'];
  spawn(edge, [`--app=${world.api}/`, `--user-data-dir=${profile}`, ...flags], { stdio: 'ignore' });
  world.pickerProcess = await browserProcess(basename(profile));

  world.close = async () => {
    // With its children, which would otherwise keep the profile busy.
    await promisify(execFile)('taskkill', ['/PID', String(world.pickerProcess), '/T', '/F']).catch(() => {});
    clients.forEach((socket) => socket.destroy());
    server.close();
    http.closeAllConnections();
    http.close();
    await rm(profile, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 }).catch(() => {});
  };
  return world;
}
