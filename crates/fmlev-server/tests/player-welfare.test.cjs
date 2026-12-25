const { test } = require('node:test');
const assert = require('node:assert/strict');
const { html } = require('./helpers/ui.cjs');
const { createUi } = require('./helpers/fake-dom.cjs');

const welfare = (days, open) => ({ injuries: days ? [{ name: 'calf strain', days_left: days }] : [], condition: 8600, match_sharpness: 9100, jadedness: 0, open_concerns: open });
const ids = ['player-heal', 'player-clear-unhappiness', 'player-welfare-status', 'squad-tools-status'];

function app(fetch) {
  const ui = createUi({ ids, tabs: ['tab-player'], extra: { confirm: () => true }, fetch });
  ui.run("state.connected = true; state.activePlayer = { id: 5, name: 'Test' }; state.activeClub = { club_id: 7, club_name: 'Club' }; clearPlayerWelfare();");
  return ui;
}

test('heal reads the identity first, sends the opt-in and shows the result', async () => {
  const ui = app(async (_, r) => ({ ok: true, json: async () => ({ player_id: 5, player_uid: 50, changed: r.method === 'PUT', welfare: welfare(r.method === 'PUT' ? 1 : 9, 0) }) }));
  assert.match(html, /id="player-welfare-panel"/);
  assert.equal(await ui.run('loadPlayerWelfare()'), true);
  assert.match(ui.els['player-welfare-status'].innerText, /calf strain, 9 days left/);
  assert.equal(await ui.run("applyPlayerWelfare('heal')"), true);
  assert.match(ui.els['player-welfare-status'].innerText, /Healed.*1 day left/);
  assert.deepEqual(ui.requests.map(r => r.body), [{ player_id: 5 }, { player_id: 5, player_uid: 50, action: 'heal', experimental: true }]);
});

test('a refused write shows the reason and a detached editor sends nothing', async () => {
  const ui = app(async () => ({ ok: false, json: async () => ({ message: 'Injury list failed validation' }) }));
  assert.equal(await ui.run("applyPlayerWelfare('clear_unhappiness')"), false);
  assert.match(ui.els['player-welfare-status'].innerText, /Injury list failed validation/);
  const sent = ui.requests.length;
  ui.run('state.connected = false');
  assert.equal(await ui.run("applyPlayerWelfare('heal')"), false);
  assert.equal(await ui.run("applySquadWelfare('heal')"), false);
  assert.equal(ui.requests.length, sent);
});

test('squad actions target the selected club', async () => {
  const ui = app(async () => ({ ok: true, json: async () => ({ message: 'Unhappiness removed: 2 changed' }) }));
  assert.equal(await ui.run("applySquadWelfare('clear_unhappiness')"), true);
  assert.deepEqual([ui.requests[0].url, ui.requests[0].body], ['/api/club/welfare', { club_id: 7, action: 'clear_unhappiness', experimental: true }]);
  assert.match(ui.els['squad-tools-status'].textContent, /2 changed/);
});
