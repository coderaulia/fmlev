const { test } = require('node:test');
const assert = require('node:assert/strict');
const { createUi } = require('./helpers/fake-dom.cjs');
const { read } = require('./helpers/ui.cjs');

const reply = (map) => async (url) => {
  const hit = map[url];
  if (!hit) return { ok: false, json: async () => ({ message: 'no route' }) };
  return { ok: hit.ok !== false, json: async () => hit.body };
};

function app(map = {}, connected = true, club = { club_id: 7, club_name: 'Club' }) {
  const ui = createUi({ fetch: reply(map), ids: ['club-registration-status', 'club-registration-list'], tabs: ['tab-club'] });
  ui.run(`state.connected = ${connected}; state.activeClub = ${JSON.stringify(club)};`);
  return ui;
}

test('the card is on the club page and its script is registered', () => {
  const html = read('pages/club.html');
  assert.match(html, /id="club-registration-card"[^>]*data-live-editor="true"/);
  assert.match(html, /setClubRegistrationAnytime\(true\)/);
  assert.match(html, /setClubRegistrationAnytime\(false\)/);
  assert.ok(JSON.parse(read('manifest.json')).scripts.includes('js/pages/club-registration.js'));
});

test('enabling sends the club and lists each competition result', async () => {
  const ui = app({ '/api/club/registration': { body: {
    message: 'Registration allowed anytime on 1 competition(s).', manager_flag: true, squad_number_flag: true,
    competitions: [
      { name: 'Super League', action: 'opened', gate_after: true, confirmed: true, in_league_table: true, no_deadline_rule: true },
      { name: 'Champions League', action: 'skipped', gate_after: true, confirmed: false, reason: 'not proven' },
      { name: 'Lower League', action: 'skipped', gate_after: null, confirmed: true, in_league_table: false, reason: 'No active stage' },
    ] } } });
  assert.equal(await ui.run('setClubRegistrationAnytime(true)'), true);
  assert.deepEqual(ui.requests.map(r => [r.url, r.body]), [['/api/club/registration', { club_id: 7, enabled: true }]]);
  const list = ui.els['club-registration-list'].textContent;
  assert.match(list, /Super League: opened, gate open, no deadline \(league table\)/);
  assert.match(list, /Champions League: skipped, gate open \(linked, not proven\) - not proven/);
  assert.match(list, /Lower League: skipped, gate no active stage \(current league\)/);
  assert.match(ui.els['club-registration-status'].textContent, /Manager registration bit on/);
});

test('restoring sends enabled false and errors are shown', async () => {
  const ui = app({ '/api/club/registration': { ok: false, body: { message: 'No competition could be opened' } } });
  assert.equal(await ui.run('setClubRegistrationAnytime(false)'), false);
  assert.deepEqual(ui.requests[0].body, { club_id: 7, enabled: false });
  assert.equal(ui.els['club-registration-status'].textContent, 'No competition could be opened');
});

test('nothing is sent while detached or without a club', async () => {
  assert.equal(await app({}, false).run('setClubRegistrationAnytime(true)'), false);
  const none = app({}, true, { club_id: 0 });
  assert.equal(await none.run('setClubRegistrationAnytime(true)'), false);
  assert.equal(none.requests.length, 0);
});
