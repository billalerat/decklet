// Built with Elgato's own SDK: proves that Decklet speaks the same protocol as the real app.
import { writeFileSync } from 'node:fs';
import streamDeck, { SingletonAction } from '@elgato/streamdeck';

class Toggle extends SingletonAction {
  manifestId = 'com.test.sdk.toggle';

  async onKeyDown({ action }) {
    const { presses = 0 } = await action.getSettings();
    const { total = 0 } = await streamDeck.settings.getGlobalSettings();
    await action.setSettings({ presses: presses + 1 });
    await streamDeck.settings.setGlobalSettings({ total: total + 1 });
    await action.setTitle(`${presses + 1}/${total + 1}`);
    await action.showOk();
  }

  onSendToPlugin({ payload }) {
    return streamDeck.ui.sendToPropertyInspector({ pong: payload.ping });
  }
}

class Crash extends SingletonAction {
  manifestId = 'com.test.sdk.crash';

  onWillAppear({ action }) {
    return action.setTitle('prêt');
  }

  onKeyDown() {
    process.exit(3);
  }
}

writeFileSync('pid.txt', String(process.pid));
streamDeck.actions.registerAction(new Toggle());
streamDeck.actions.registerAction(new Crash());
streamDeck.connect();
