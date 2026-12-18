import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createServer } from 'vite'

const server = await createServer({
  configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => server.close())
const {
  assignValue, canSwitchProfile, editProfile, keyName, replaceBinding, supported, togglePlugin, valuesOf,
} = await server.ssrLoadModule('/src/model.ts')
const { groupNames, render, visibleRows } = await server.ssrLoadModule('/src/view.ts')
const catalog = JSON.parse(readFileSync(new URL('../catalog.json', import.meta.url)))
const cores = ['vodka', 'larp', 'kovak', 'bogdy'].map(base => ({ id: base, base, name: base, version: '1', available: true }))
function fixture() {
  const config = {
    gameDir: 'D:/game', profiles: { '默认': {} }, profile: '默认', core: 'vodka',
    theme: 'dark', mods: true, plugins: {}, skipIntro: true,
  }
  return {
    boot: { config, cores, plugins: [], dataDir: 'data', modsDir: 'mods' },
    catalog, status: { running: false, revision: 0, logs: [] },
    tab: 'settings', group: '', query: '', changedOnly: false, invalidPath: '', pad: false,
  }
}

test('启动器使用 Dayline 品牌，VODKA 仍作为独立的游戏核心显示', () => {
  assert.match(readFileSync(new URL('../index.html', import.meta.url), 'utf8'), /<title>Dayline<\/title>/)
  const v = fixture()
  v.boot.cores = cores.map(c => c.id === 'vodka' ? { ...c, name: 'VODKA' } : c)
  for (const theme of ['dark', 'light']) {
    v.boot.config.theme = theme
    const html = render(v)
    assert.match(html, /aria-label="Dayline"><svg[^>]*>[\s\S]*?<\/svg>\s*<b>DAYLINE<\/b>/)
    assert.doesNotMatch(html.split('</aside>')[0], /vodka/i)
    assert.match(html, /data-core="vodka"[^>]*>VODKA<\/button>/)
  }
})

test('切换核心保留全部页面、分组、选项、键位和方案', () => {
  const v = fixture()
  const current = v.boot.config
  const rows = []
  current.profiles['默认'].frame_generation = '6x'
  current.profiles['默认']['control.move_up'] = 'P,Mouse4'
  const snapshot = structuredClone(current.profiles)
  for (const { id } of cores) {
    current.core = id
    const settings = []
    const order = []
    v.tab = 'settings'
    for (const group of groupNames(v)) {
      v.group = group
      order.push(...visibleRows(v).map(s => s.id))
      settings.push(render(v))
    }
    v.tab = 'keyboard'
    order.push(...visibleRows(v).map(s => s.id))
    assert.equal(order.length, catalog.length)
    assert.deepEqual(new Set(order), new Set(catalog.map(s => s.id)))
    settings.push(render(v))
    v.tab = 'home'
    settings.push(render(v))
    rows.push({ order, controls: settings.join('').match(/(?:data-(?:select|choice|group|bind|unbind)|value)="[^"]*"/g) })
    assert.deepEqual(current.profiles, snapshot)
  }
  for (const row of rows) assert.deepEqual(row, rows[0])
})

test('某核心不支持的值仍显示为已选，且禁用', () => {
  const v = fixture()
  const def = catalog.find(d => d.id === 'frame_generation')
  v.group = def.group
  assignValue(v.boot.config, def, '6x')
  assert.ok(supported(def, 'larp', '6x'))
  assert.ok(!supported(def, 'vodka', '6x'))
  assert.match(render(v), /data-choice="frame_generation" value="6x"\s+aria-pressed="true" disabled/)
  v.boot.config.core = 'larp'
  assert.match(render(v), /data-choice="frame_generation" value="6x"\s+aria-pressed="true"\s+title=/)
  assignValue(v.boot.config, def, def.default)
  assert.deepEqual(valuesOf(v.boot.config), {})
})

test('设置与按键可跨组搜索，也能只显示有改动的项目', () => {
  const v = fixture()
  v.query = '分辨率'
  assert.ok(visibleRows(v).some(d => d.id === 'resolution'))
  v.changedOnly = true
  assert.equal(visibleRows(v).length, 0)
  v.tab = 'keyboard'
  v.query = 'mouse5'
  valuesOf(v.boot.config)['control.move_up'] = 'Mouse5'
  assert.deepEqual(visibleRows(v).map(d => d.id), ['control.move_up'])
})

test('方案可复制和重命名，复制后改键互不影响，并至少保留一个方案', () => {
  const c = fixture().boot.config
  const def = catalog.find(s => s.id === 'control.move_up')
  assert.throws(() => editProfile(c, 'delete', ''))
  editProfile(c, 'copy', '  备用  ')
  assignValue(c, def, '')
  assert.equal(valuesOf(c)[def.id], '')
  assert.deepEqual(c.profiles['默认'], {})
  for (const name of ['默认', '__proto__', ' ', 'x'.repeat(41)]) assert.throws(() => editProfile(c, 'rename', name))
  editProfile(c, 'rename', '键鼠')
  assert.equal(c.profile, '键鼠')
  assert.equal(c.profiles['备用'], undefined)
  editProfile(c, 'delete', '')
  assert.equal(c.profile, '默认')
})

test('录入按键、单键替换、添加、删除、去重和解绑', () => {
  assert.equal(keyName('ShiftLeft', 'Shift'), 'Shift')
  assert.equal(keyName('F12', 'F12'), 'F12')
  assert.equal(keyName('Numpad3', '3'), '0x63')
  assert.equal(keyName('KeyA', 'a'), 'A')
  assert.equal(replaceBinding('P,Q', 0, 'Mouse4', true), 'Mouse4')
  assert.equal(replaceBinding('P,Q', 0, '', true), 'Q')
  assert.equal(replaceBinding('P', 1, 'Mouse5', false), 'P,Mouse5')
  assert.equal(replaceBinding('P,Q', 1, 'P', false), 'P')
  assert.equal(replaceBinding('P', 0, '', false), '')
})

test('ChaosAddon 和 Kerosene 的联动服从当前核心的兼容性', () => {
  const c = fixture().boot.config
  const plugins = ['chaos', 'kerosene'].map(id => ({ id, compatible: true, enabled: false }))
  togglePlugin(c, plugins, 'chaos')
  assert.deepEqual(c.plugins, { chaos: true, kerosene: true })
  togglePlugin(c, plugins, 'kerosene')
  assert.deepEqual(c.plugins, { chaos: false, kerosene: false })
  plugins[1].compatible = false
  assert.throws(() => togglePlugin(c, plugins, 'kerosene'))
  assert.throws(() => togglePlugin(c, plugins, 'chaos'))
  assert.deepEqual(c.plugins, { chaos: false, kerosene: false })
})

test('运行时可以停止、查看日志和打开目录，不能修改设置、切换核心或备份', () => {
  const v = fixture()
  v.status.running = true
  v.tab = 'home'
  assert.match(render(v), /data-action="stop"/)
  assert.match(render(v), /data-choice="frame_generation"[^>]+disabled/)
  assert.match(render(v), /data-core="larp"[^>]+disabled/)
  v.tab = 'saves'
  assert.match(render(v), /data-action="backup"[^>]+disabled/)
  assert.doesNotMatch(render(v), /data-action="open-data"[^>]+disabled/)
  v.tab = 'logs'
  v.status.logs = ['<script>alert(1)</script>']
  assert.match(render(v), /&lt;script&gt;/)
  assert.doesNotMatch(render(v), /<script>/)
})

const builtins = ['kerosene', 'vicemenu', 'bogdymenu', 'chaos', 'garage']
function modFixture() {
  const v = fixture()
  v.tab = 'mods'
  v.boot.config.core = 'bogdy'
  v.boot.plugins = [...builtins, 'user:local'].map(id => ({
    id, name: id, version: '1', description: '', compatible: true, enabled: id === 'kerosene',
  }))
  v.boot.config.plugins['user:local'] = true
  return v
}

test('三个修改器互斥，开关扩展会联动对应的修改器，不影响其他插件', () => {
  const { config, plugins } = modFixture().boot
  const change = (id, ...expected) => {
    togglePlugin(config, plugins, id)
    assert.deepEqual(plugins.filter(p => config.plugins[p.id] ?? p.enabled).map(p => p.id), [...expected, 'user:local'])
  }
  change('garage', 'vicemenu', 'garage')
  change('garage', 'vicemenu')
  change('garage', 'vicemenu', 'garage')
  change('vicemenu')
  change('chaos', 'kerosene', 'chaos')
  change('vicemenu', 'vicemenu')
  change('garage', 'vicemenu', 'garage')
  change('chaos', 'kerosene', 'chaos')
  change('bogdymenu', 'bogdymenu')
  change('bogdymenu')
  change('chaos', 'kerosene', 'chaos')
  change('chaos', 'kerosene')
  change('kerosene')
})

test('缺少必需的修改器时，打开扩展失败且保持原选择', () => {
  const { config, plugins } = modFixture().boot
  togglePlugin(config, plugins, 'chaos')
  const before = structuredClone(config)
  plugins.find(p => p.id === 'vicemenu').compatible = false
  assert.throws(() => togglePlugin(config, plugins, 'garage'), /ViceMenu/)
  assert.deepEqual(config, before)
})

test('在其他核心下保留 BogdyMenu 的选择，说明暂停原因，仍可手动关闭', () => {
  const v = modFixture()
  const { config, plugins } = v.boot
  togglePlugin(config, plugins, 'bogdymenu')
  config.core = 'larp'
  plugins.find(p => p.id === 'bogdymenu').compatible = false
  const before = structuredClone(config)
  assert.match(render(v), /仅支持 Bogdy 核心，已保留选择，当前不加载/)
  assert.match(render(v), /data-plugin="bogdymenu"\s+aria-checked="true"/)
  assert.deepEqual(config, before)
  togglePlugin(config, plugins, 'bogdymenu')
  assert.match(render(v), /data-plugin="bogdymenu"\s+aria-checked="false" disabled/)
  assert.throws(() => togglePlugin(config, plugins, 'bogdymenu'))
})

test('取消选择、重复选择当前方案和同名重命名都不改变设置', () => {
  const c = modFixture().boot.config
  c.profiles['默认'] = { frame_generation: '6x', 'control.move_up': 'P' }
  c.profiles['备用'] = { frame_generation: '2x' }
  const before = structuredClone(c)
  assert.ok(canSwitchProfile(c, '备用'))
  for (const value of ['', '默认', '未知', '__proto__']) assert.ok(!canSwitchProfile(c, value))
  editProfile(c, 'rename', ' 默认 ')
  assert.deepEqual(c, before)
})

test('F10 is reserved and a single-key adapter preserves a multi-key profile', () => {
  assert.equal(keyName('F10', 'F10'), undefined)
  const view = fixture()
  view.tab = 'keyboard'
  view.boot.config.core = 'larp'
  const settings = valuesOf(view.boot.config)
  settings['control.shoot_key'] = 'Mouse4, Mouse5'
  assert.match(render(view), /当前核心只使用第一个键/)
  view.boot.config.core = 'vodka'
  assert.doesNotMatch(render(view), /当前核心只使用第一个键/)
  assert.equal(settings['control.shoot_key'], 'Mouse4, Mouse5')
})
