const { test } = require('node:test');
const assert = require('node:assert/strict');
const { createUi } = require('./helpers/fake-dom.cjs');

test('amounts accept short forms and both thousands separators, and refuse anything unclear', () => {
  const ui = createUi({ ids: [], tabs: ['tab-player'] });
  const parse = text => ui.run(`parseAmount(${JSON.stringify(text)})`);
  for (const [text, amount] of [['1500000', 1500000], ['1,500,000', 1500000], ['1.500.000', 1500000],
    ['£1.5m', 1500000], ['750k', 750000], ['2 bn', 2000000000], ['1,5m', 1500000]]) assert.equal(parse(text), amount, text);
  for (const text of ['', '1.5', '1,50', '-5', 'abc', '1.5mm', '12,34,567']) assert.ok(Number.isNaN(parse(text)), text);
});
