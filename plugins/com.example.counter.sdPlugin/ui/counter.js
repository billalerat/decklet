const step = document.getElementById('step');
const message = document.getElementById('message');

// Called by the Stream Deck application once the page is loaded.
window.connectElgatoStreamDeckSocket = (port, uuid, registerEvent, _info, actionInfo) => {
  const { action, payload } = JSON.parse(actionInfo);
  let { settings } = payload;
  const socket = new WebSocket(`ws://127.0.0.1:${port}`);
  const send = (event, data) => socket.send(JSON.stringify({ event, action, context: uuid, payload: data }));
  const show = () => {
    step.value = settings.step ?? 1;
  };

  show();
  socket.onopen = () => socket.send(JSON.stringify({ event: registerEvent, uuid }));
  socket.onmessage = ({ data }) => {
    const received = JSON.parse(data);
    if (received.event === 'didReceiveSettings') {
      ({ settings } = received.payload);
      if (document.activeElement !== step) show();
    }
    if (received.event === 'sendToPropertyInspector') message.textContent = received.payload.message;
  };

  step.addEventListener('input', () => {
    const value = step.valueAsNumber;
    if (!Number.isInteger(value) || value < 1) return;
    settings = { ...settings, step: value };
    send('setSettings', settings);
  });
  document.getElementById('reset').addEventListener('click', () => send('sendToPlugin', { command: 'reset' }));
};
