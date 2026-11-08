const { test } = require("node:test");
const assert = require("node:assert/strict");
const { createUi } = require("./helpers/fake-dom.cjs");

const ok = data => ({ ok: true, json: async () => data });
const player = { id: 42, name: "Test Player" };
const identity = { player_id: 42, player_uid: 4321 };
const today = { year: 2026, day: 14 };
const loan = {
  parent_club_id: 3, borrowing_club_id: 4, start: { year: 2026, day: 4 }, end: { year: 2026, day: 181 }
};
const promise = {
  address: 200000, manager_id: 6, title: "Find loan move", start: { year: 2025, day: 364 },
  end: { year: 2026, day: 245 }
};
const ids = ["player-loan-end", "player-loan-status", "player-loan-apply",
  "player-promise-end", "player-promise-status", "player-promise-apply"];

function editor(fetch) {
  const ui = createUi({ fetch, ids, extra: { confirm: () => true } });
  ui.run(`state.connected = true; state.activePlayer = ${JSON.stringify(player)};`);
  return ui;
}

test("scheduling a return sends the loaded loan and rejects today's date", async () => {
  const ui = editor(async (_url, req) => ok({
    ...identity, today, loan: { ...loan, end: JSON.parse(req.body).end || loan.end }
  }));
  assert.equal(await ui.run("loadPlayerLoan()"), true);
  ui.els["player-loan-end"].value = "2026-01-14";
  assert.equal(await ui.run("schedulePlayerLoanReturn()"), false);
  ui.els["player-loan-end"].value = "2026-01-15";
  assert.equal(await ui.run("schedulePlayerLoanReturn()"), true);
  assert.deepEqual(ui.requests[1].body, { ...identity, expected: loan, end: { year: 2026, day: 15 } });
  assert.match(ui.els["player-loan-status"].innerText, /Advance FM26/);
});

test("an unmatched loan or promise keeps the corresponding edit unavailable", async () => {
  const ui = editor(async url => ok(url.endsWith("/loan") ? { ...identity, today, loan: null }
    : { ...identity, promises: [promise, { ...promise, address: 200008 }] }));
  await ui.run("loadPlayerLoan()");
  await ui.run("loadPlayerPromise()");
  assert.equal(ui.els["player-loan-apply"].disabled, true);
  assert.equal(ui.els["player-promise-apply"].disabled, true);
});

test("the promise editor refuses a different selection and submits only a deadline extension", async () => {
  const ui = editor(async (_url, req) => req.method === "POST"
    ? ok({ ...identity, promises: [promise] })
    : ok({ ...promise, end: JSON.parse(req.body).end }));
  assert.equal(await ui.run("loadPlayerPromise()"), true);
  ui.els["player-promise-end"].value = "2026-09-09";
  ui.run("state.activePlayer = { id: 43 };");
  assert.equal(await ui.run("extendPlayerPromise()"), false);
  ui.run("state.activePlayer = { id: 42, name: 'Test Player' };");
  assert.equal(await ui.run("extendPlayerPromise()"), true);
  assert.deepEqual(ui.requests[1].body, {
    ...identity, address: promise.address, manager_id: promise.manager_id, start: promise.start,
    expected_end: promise.end, end: { year: 2026, day: 252 }
  });
  assert.equal(ui.els["player-promise-apply"].disabled, true);
});
