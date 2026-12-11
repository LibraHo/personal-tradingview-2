import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {createThemeModel} = await loadTS('themeModel');
const model = createThemeModel('light');
assert.deepEqual(model.state(), {theme:'light', ready:false, saving:false, error:''});
assert.equal(model.write(), null);
assert.equal(model.read(true), 0);
const first = model.read(false);
assert.ok(first);
assert.equal(model.read(false), 0);
model.finishRead(first, 'error');
assert.ok(model.state().ready);
assert.equal(model.state().error, '读取共享主题失败，请稍后重试');

const staleRead = model.read(false);
assert.equal(model.write(), 'dark');
assert.equal(model.read(false), 0);
assert.equal(model.write(), null);
model.finishWrite('dark');
model.finishRead(staleRead, 'light');
assert.equal(model.state().theme, 'dark');
assert.equal(model.state().error, '');

assert.equal(model.write(), 'light');
assert.deepEqual(model.state(), {theme:'light', ready:true, saving:true, error:''});
model.finishWrite(null);
assert.deepEqual(model.state(), {theme:'dark', ready:true, saving:false, error:'主题保存失败，请重试'});
const obsolete = model.read(false);
model.cancelRead();
const fresh = model.read(false);
model.finishRead(obsolete, 'error');
model.finishRead(fresh, 'light');
assert.deepEqual(model.state(), {theme:'light', ready:true, saving:false, error:''});
const second = createThemeModel('dark');
assert.equal(model.state().theme, 'light');
assert.equal(second.state().theme, 'dark');
