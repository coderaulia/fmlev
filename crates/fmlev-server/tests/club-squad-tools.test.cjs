const { test } = require('node:test');
const assert = require('node:assert/strict');
const { createUi } = require('./helpers/fake-dom.cjs');
const { read } = require('./helpers/ui.cjs');

const reply = (map) => async (url) => {
  const hit = map[url];
  if (!hit) return { ok: false, json: async () => ({ message: 'no route' }) };
  return { ok: hit.ok !== false, json: async () => hit.body };
};

function app(map = {}, connected = true) {
  const ui = createUi({
    fetch: reply(map),
    ids: ['squad-tools-years', 'squad-tools-all', 'squad-tools-status', 'unsackable-experimental', 'unsackable-on', 'unsackable-off', 'unsackable-state'],
    tabs: ['tab-club'],
  });
  ui.run(`state.connected = ${connected}; state.activeClub = { club_id: 7, club_name: 'Club' };`);
  return ui;
}

test('the card is on the club page, registered, and unsackable is opt-in', () => {
  const html = read('pages/club.html');
  assert.match(html, /id="squad-tools-card"[^>]*data-live-editor="true"/);
  assert.match(html, /<input id="unsackable-experimental" type="checkbox"/);
  assert.match(html, /id="unsackable-on" class="btn btn-sm" disabled/);
  assert.match(html, /Unverified in game/);
  assert.ok(JSON.parse(read('manifest.json')).scripts.includes('js/pages/club-squad-tools.js'));
});

test('squad tools send years and all squads only when applicable', async () => {
  const ui = app({ '/api/club/squad-tool': { body: { message: 'destroy: 25 changed, 0 unchanged, 1 skipped' } } });
  assert.equal(await ui.run("applySquadTool('destroy')"), true);
  ui.els['squad-tools-years'].value = '3';
  assert.equal(await ui.run("applySquadTool('renew')"), true);
  ui.els['squad-tools-all'].checked = true;
  assert.equal(await ui.run("applySquadTool('renew')"), true);
  assert.deepEqual(ui.requests.map(r => [r.url, r.body]), [
    ['/api/club/squad-tool', { club_id: 7, tool: 'destroy' }],
    ['/api/club/squad-tool', { club_id: 7, tool: 'renew', years: 3 }],
    ['/api/club/squad-tool', { club_id: 7, tool: 'renew', years: 3, all_squads: true }],
  ]);
  assert.match(ui.els['squad-tools-status'].textContent, /25 changed/);
});

test('bad years, an unknown tool and a detached game send nothing', async () => {
  const ui = app();
  ui.els['squad-tools-years'].value = '0';
  assert.equal(await ui.run("applySquadTool('renew')"), false);
  assert.equal(await ui.run("applySquadTool('heal')"), false);
  const detached = app({}, false);
  assert.equal(await detached.run("applySquadTool('inspire')"), false);
  assert.equal(ui.requests.length + detached.requests.length, 0);
});

test('unsackable needs the opt-in box and always sends experimental', async () => {
  const ui = app({ '/api/manager/unsackable': { body: { enabled: true } } });
  assert.equal(await ui.run('setUnsackable(true)'), false);
  assert.equal(ui.requests.length, 0);
  ui.els['unsackable-experimental'].checked = true;
  ui.run('updateUnsackableButtons()');
  assert.equal(ui.els['unsackable-on'].disabled, false);
  assert.equal(await ui.run('setUnsackable(true)'), true);
  assert.deepEqual(ui.requests[0], { url: '/api/manager/unsackable', body: { enabled: true, experimental: true } });
  assert.match(ui.els['unsackable-state'].textContent, /unverified/);
});
