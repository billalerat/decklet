'use strict';

/** Reads "-port 1234 -pluginUUID … -registerEvent … -info …". */
exports.parseArguments = (argv) => {
  const values = {};
  for (let i = 2; i < argv.length - 1; i += 2) values[argv[i].replace(/^-+/, '')] = argv[i + 1];
  if (!values.port || !values.pluginUUID || !values.registerEvent) {
    console.error('This program must be started by a Stream Deck application.');
    process.exit(1);
  }
  return values;
};

exports.connect = (port, hello) => {
  if (typeof WebSocket === 'undefined') {
    console.error(`Node.js 22 or later is needed, this is ${process.version}.`);
    process.exit(1);
  }
  const socket = new WebSocket(`ws://127.0.0.1:${port}`);
  socket.addEventListener('open', () => socket.send(JSON.stringify(hello())));
  // The application starts the plugin again if it is still there.
  socket.addEventListener('close', () => process.exit(0));
  socket.addEventListener('error', () => process.exit(1));
  return {
    send: (message) => socket.readyState === WebSocket.OPEN && socket.send(JSON.stringify(message)),
    onMessage: (listener) => socket.addEventListener('message', ({ data }) => listener(JSON.parse(data))),
  };
};
