import assert from 'node:assert/strict';
import {loadFrozenTS, loadTS} from './test-load-ts.mjs';

const {inputIssue} = await loadTS('indicatorInputs');
const {workspaceView} = await loadTS('workspaceModel');
const reference = process.env.NAS_MARKET_V1_REFERENCE || process.env.NAS_MARKET_V1_TRADE_REFERENCE;
const v1 = reference && (await loadFrozenTS(reference, 'indicatorInputs')).inputIssue;
let compared = 0;
function check(bars, name, expected, formula = '') {
  const params = JSON.stringify({formula});
  const actual = inputIssue(bars, name, params);
  assert.equal(actual, expected);
  if (v1) {
    assert.equal(actual, v1(bars, name, params));
    compared++;
  }
}

assert.equal(inputIssue([], 'CUSTOM', 'not JSON'), '');
assert.throws(() => inputIssue([{}], 'CUSTOM', 'not JSON'), SyntaxError);
const volume = '所需的成交量（股）缺失，影响 1 根 K 线';
for (const formula of ['v', 'SMA(VoL,5)', 'C + Volume', '量V']) check([{}], 'CUSTOM', volume, formula);
for (const formula of ['V2', 'VOLUME_1', 'myVol', 'CLOSE']) check([{}], 'CUSTOM', '', formula);
for (const value of [null, undefined, false, '0', NaN, Infinity, -Infinity]) {
  check([{volume: 0}, {volume: value}], 'VWAP', volume);
}
check([{adjustment: 'qfq'}], 'CHIEF_RESONANCE', '需要不复权价格');
check([{}, {turnover: 0}], 'CHIEF_RESONANCE', '所需的成交额缺失，影响 1 根 K 线');
check([{turnover: 0}], 'CHIEF_RESONANCE_PANE', volume);
check([{fields: {}}, {}], 'INSTITUTION_TREND', '所需的逐根历史 WINNER(0.95×收盘价)缺失，影响 2 根 K 线');
check([{fields: {chip_winner_95: 0}}], 'INSTITUTION_TREND', '所需的逐根历史 COST(85)缺失，影响 1 根 K 线');
check([{fields: {chip_winner_95: 0, chip_cost_85: 0}}], 'INSTITUTION_TREND', '');
assert.equal(workspaceView('indicator_rules', {
  op: 'input_issue', spec: {providers: ['source1','source2'], adjustment:'none'},
  providers: ['source1','other'], adjustments: ['qfq'], missing: [['volume',1]],
}), '需要行情源 source1、source2');
console.log('Input validation, formula tokens and issue priority passed, V1 comparisons', compared);
