const { test } = require('node:test');
const assert = require('node:assert/strict');
const { html } = require('./helpers/ui.cjs');
const { createUi } = require('./helpers/fake-dom.cjs');

test('Player tools edit native morale with the UID and the last read value', async () => {
  const ids = ['player-morale-value', 'player-morale-apply', 'player-morale-status'];
  const ui = createUi({
    ids, tabs: ['tab-player'], extra: { confirm: () => true },
    fetch: async (_, request) => ({ ok: true, json: async () => ({
      player_id: 5, player_uid: 500, value: request.method === 'PUT' ? 20 : 12,
    }) }),
  });
  assert.match(html, /id="player-morale-editor"/);
  ui.run("state.connected = true; state.activePlayer = { id: 5 }; clearPlayerMorale();");
  assert.equal(ui.els['player-morale-apply'].disabled, true);
  assert.equal(await ui.run('loadPlayerMorale()'), true);
  assert.equal(ui.els['player-morale-value'].value, 12);
  ui.els['player-morale-value'].value = '20';
  ui.run('state.activePlayer = { id: 6 };');
  assert.equal(await ui.run('applyPlayerMorale()'), false);
  ui.run('state.activePlayer = { id: 5 };');
  assert.equal(await ui.run('applyPlayerMorale()'), true);
  assert.deepEqual(ui.requests.map(r => [r.url, r.body]), [
    ['/api/player/morale', { player_id: 5 }],
    ['/api/player/morale', { player_id: 5, player_uid: 500, expected: 12, value: 20 }],
  ]);
});

test('freeze sends the selected player identity and can stop after switching players', async () => {
  const ui = createUi({
    ids: ['player-morale-value', 'player-freeze-start', 'player-freeze-status'],
    tabs: ['tab-player'], extra: { confirm: () => true },
    fetch: async (url, request) => ({ ok: true, json: async () => (
      url === '/api/player/morale'
        ? { player_id: 5, player_uid: 500, value: 12 }
        : { active: request.method === 'PUT' ? JSON.parse(request.body) : null }
    ) }),
  });
  ui.run("state.connected = true; state.activePlayer = { id: 5 }; clearPlayerMorale();");
  assert.equal(ui.els['player-freeze-start'].disabled, true);
  assert.equal(await ui.run('loadPlayerMorale()'), true);
  ui.els['player-morale-value'].value = '18';
  assert.equal(await ui.run('setPlayerFreeze(true)'), true);
  assert.match(ui.els['player-freeze-status'].textContent, /18\/20/);
  ui.run('state.activePlayer = { id: 6 };');
  assert.equal(await ui.run('setPlayerFreeze(true)'), false);
  assert.equal(await ui.run('setPlayerFreeze(false)'), true);
  assert.deepEqual(ui.requests.slice(1).map(r => [r.url, r.body]), [
    ['/api/player/freeze', { player_id: 5, player_uid: 500, morale: 18 }],
    ['/api/player/freeze', undefined],
  ]);
});
