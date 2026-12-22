// Minimal Stream Deck plugin, without any dependency: it shows the raw protocol of the SDK.
'use strict';

const { connect, parseArguments } = require('./connection.js');

const { port, pluginUUID, registerEvent } = parseArguments(process.argv);
const socket = connect(port, () => ({ event: registerEvent, uuid: pluginUUID }));

/** Counts of the visible keys, by context: faster than waiting for the saved settings. */
const counters = new Map();

const send = (event, context, payload) => socket.send({ event, context, payload });
const show = (context) => send('setTitle', context, { title: String(counters.get(context)?.count ?? 0) });

/** Settings come from a file or a form: never trust their types. */
const read = ({ count, step }) => ({ count: Number(count) || 0, step: Number(step) || 1 });

function save(context, settings) {
  counters.set(context, settings);
  send('setSettings', context, settings);
  show(context);
}

socket.onMessage(({ event, context, payload }) => {
  switch (event) {
    case 'willAppear':
    case 'didReceiveSettings':
      counters.set(context, read(payload.settings));
      show(context);
      break;
    case 'willDisappear':
      counters.delete(context);
      break;
    case 'keyDown': {
      const { count, step } = counters.get(context) ?? read(payload.settings);
      save(context, { count: count + step, step });
      break;
    }
    case 'sendToPlugin':
      if (payload?.command === 'reset') {
        const { step } = counters.get(context) ?? read({});
        save(context, { count: 0, step });
        send('showOk', context);
        send('sendToPropertyInspector', context, { message: 'Compteur remis à zéro.' });
      }
      break;
  }
});
