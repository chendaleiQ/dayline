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
  assignGarageKey, assignTrainerKey, assignValue, autoUpdateTarget, canSwitchProfile, editProfile, keyName, newer, replaceBinding, sessionLocked, supported, togglePlugin, valuesOf,
} = await server.ssrLoadModule('/src/model.ts')
const { groupNames, render, visibleRows } = await server.ssrLoadModule('/src/view.ts')
const catalog = JSON.parse(readFileSync(new URL('../catalog.json', import.meta.url)))
const cores = ['vodka', 'larp', 'kovak'].map(base => ({ id: base, base, name: base, version: '1', available: true }))
function fixture() {
  const config = {
    gameDir: 'D:/game', profiles: { '默认': {} }, profile: '默认', core: 'vodka',
    theme: 'dark', mods: true, plugins: {}, skipIntro: true,
  }
  return {
    update: {}, boot: { automatic: true, config, cores, plugins: [], dataDir: 'data', modsDir: 'mods',
      sharedSaves: true, saveChoices: [], hasSaves: false },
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

test('旧方案中的两种超宽分辨率和 120 FPS 在 VODKA 恢复可用，切换核心保留原值', () => {
  const v = fixture()
  v.changedOnly = true
  const values = valuesOf(v.boot.config)
  for (const { id: core } of cores) {
    v.boot.config.core = core
    for (const [resolution, rate, label] of [['3840x1600', '120', '120'], ['2560x1080', 'unlimited', '不限']]) {
      const old = { resolution, frame_rate: rate, ultrawide: 'auto', hdr: 'auto' }
      Object.assign(values, old)
      const html = render(v)
      const restored = core === 'vodka' && rate === '120'
      const wide = core === 'vodka'
      assert.equal(html.match(/此值不支持，已保留/g)?.length, 4 - Number(wide) - Number(restored))
      const option = `value="${resolution}" ${wide ? '' : 'disabled'} selected>${resolution.replace('x', ' × ')}`
      assert.ok(html.includes(option + (wide ? '' : ' · 不支持') + '</option>'))
      for (const [id, text] of [['frame_rate', label], ['ultrawide', '自动'], ['hdr', '自动']]) {
        if (id === 'frame_rate' && restored) {
          assert.match(html, /data-choice="frame_rate" value="120"\s+aria-pressed="true"\s+title="120 FPS">120<\/button>/)
          continue
        }
        assert.match(html, new RegExp(`data-choice="${id}" value="${old[id]}"\\s+aria-pressed="true" disabled[^>]*>${text}</button>`))
      }
      assert.deepEqual(values, old)
      for (const def of visibleRows(v)) {
        assert.equal(supported(def, core, values[def.id]), def.id === 'resolution' ? wide : def.id === 'frame_rate' && restored)
        assignValue(v.boot.config, def, def.default)
      }
      assert.deepEqual(values, {})
      assert.doesNotMatch(render(v), /此值不支持，已保留/)
    }
  }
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
  assert.equal(replaceBinding('P,Q', 0, 'Mouse4', true), 'Mouse4,Q')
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

test('首次选好目录就可选预编译或直接开始，导入的本地核心不参与预编译', () => {
  const v = fixture()
  v.tab = 'home'
  const html = render(v)
  assert.match(html, /依次处理三个核心/)
  assert.match(html, /管线只按本机记录预编译，新场景仍可能补编/)
  for (const action of ['play', 'precompile', 'precompile-all']) {
    assert.match(html, new RegExp(`data-action="${action}"(?![^>]*disabled)`))
  }
  v.boot.cores = [...cores, {...cores[0], id:'local-vodka'}]
  v.boot.config.core = 'local-vodka'
  assert.match(render(v), /data-action="precompile"[^>]*disabled/)
  assert.doesNotMatch(render(v), /data-action="(?:precompile-all|play)"[^>]*disabled/)
  v.boot.config.core = 'vodka'
  for (const [path, error, running] of [['', '', false], ['D:/game', '目录无效', false], ['D:/game', '', true]]) {
    v.boot.config.gameDir = path
    v.invalidPath = error
    v.status.running = running
    assert.equal(render(v).match(/data-action="precompile(?:-all)?"[^>]*disabled/g)?.length, 2)
  }
})

function compilingFixture() {
  const v = updateFixture()
  v.tab = 'home'
  v.status.precompile = {
    active:true, stopping:false, core:'LARP', current:2, total:3,
    stage:'准备着色器', elapsed:61, done:0, count:0, results:['VODKA <完成>'],
  }
  return v
}

test('按当前核心和阶段显示实际进度，未知总量时不估算，取消需等核心确认', () => {
  const v = compilingFixture()
  const task = v.status.precompile
  const html = render(v)
  assert.match(html, /LARP（2\/3） · 准备着色器/)
  assert.match(html, /本阶段已用 1 分 1 秒/)
  assert.match(html, /VODKA &lt;完成&gt;/)
  assert.doesNotMatch(html, /<progress[^>]+value=|预计|剩余|data-action="cancel-precompile"[^>]*disabled/)
  task.done = 17
  assert.match(render(v), /已处理 17 项/)
  assert.doesNotMatch(render(v), /<progress[^>]+value=/)
  Object.assign(task, {stage:'编译管线', done:25, count:100})
  assert.match(render(v), /25 \/ 100/)
  assert.match(render(v), /<progress[^>]+value="25" max="100"/)
  task.stopping = true
  assert.match(render(v), /data-action="cancel-precompile"[^>]*disabled/)
  assert.equal(sessionLocked(v.status), true)
  Object.assign(task, {active:false, stopping:false, stage:'已取消', results:['LARP <失败>']})
  const end = render(v)
  assert.match(end, /已取消/)
  assert.doesNotMatch(end, /已保存的缓存可复用/)
  assert.match(end, /LARP &lt;失败&gt;/)
  assert.doesNotMatch(end, /<progress|cancel-precompile|data-action="play"[^>]*disabled/)
  assert.equal(autoUpdateTarget(v.update, true, sessionLocked(v.status)), 'v0.1.10')
})

test('预编译结束按各核心的真实结果显示记录来源和缓存警告', () => {
  const v = compilingFixture()
  Object.assign(v.status.precompile, {
    active:false, stage:'预编译结束，有未完成项目',
    results:['VODKA · 暂无历史管线', 'LARP · 采用本机 VODKA 记录，缓存未完整保存'],
  })
  const html = render(v)
  assert.match(html, /预编译结束，有未完成项目/)
  assert.match(html, /VODKA · 暂无历史管线/)
  assert.match(html, /LARP · 采用本机 VODKA 记录，缓存未完整保存/)
  assert.doesNotMatch(html, /缓存可复用|预编译完成/)
})

test('预编译时仍可查看日志，禁止启动、改设置、导入、备份和自动或手动安装更新', () => {
  const v = compilingFixture()
  assert.equal(autoUpdateTarget(v.update, true, sessionLocked(v.status)), undefined)
  for (const [tab, actions] of Object.entries({
    home:['game','profiles','skipIntro','import','play','theme'], mods:['plugin','mods'],
    saves:['saves','backup'], updates:['check-update','automatic','rollback','install-update'],
  })) {
    v.tab = tab
    const html = render(v)
    assert.match(html, /data-core="larp"[^>]+disabled/)
    assert.match(html, /data-select="profile"[^>]+disabled/)
    for (const action of actions) assert.match(html, new RegExp(`data-action="${action}"[^>]+disabled`))
  }
  v.tab = 'keyboard'
  assert.match(render(v), /data-bind="[^"]+"[^>]+disabled/)
  v.tab = 'logs'
  v.status.logs = ['LARP...']
  assert.match(render(v), /LARP\.\.\.<\/pre>/)
  assert.doesNotMatch(render(v), /data-action="(?:copy|open-logs)"[^>]+disabled|<main inert>/)
})

const builtins = ['kerosene', 'vicemenu', 'chaos', 'garage']
function modFixture() {
  const v = fixture()
  v.tab = 'mods'
  v.boot.plugins = [...builtins, 'user:local'].map(id => ({
    id, name: id, version: '1', description: '', compatible: true, enabled: id === 'kerosene',
  }))
  v.boot.config.plugins['user:local'] = true
  return v
}

test('两个修改器互斥，开关扩展会联动对应的修改器，不影响其他插件', () => {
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

test('旧配置回落后使用后端选定的核心，不显示已移除的插件，保留现有方案', () => {
  const v = modFixture()
  const { config } = v.boot
  config.core = 'vodka'
  config.plugins.retired = true
  valuesOf(config)['control.move_up'] = 'P,Mouse4'
  const before = structuredClone(config)
  const html = render(v)
  assert.deepEqual([...html.matchAll(/data-core="([^"]+)"/g)].map(m => m[1]), ['vodka', 'larp', 'kovak'])
  assert.match(html, /data-core="vodka"[^>]+aria-pressed="true"/)
  assert.match(html, /data-action="play"[^>]*>/)
  assert.doesNotMatch(html, /data-action="play"[^>]*disabled/)
  assert.doesNotMatch(html, /data-plugin="retired"/)
  assert.deepEqual(config, before)
})

test('在其他核心下保留不兼容插件的选择，说明暂停原因，仍可手动关闭', () => {
  const v = modFixture()
  const { config, plugins } = v.boot
  config.core = 'larp'
  plugins.find(p => p.id === 'user:local').compatible = false
  const before = structuredClone(config)
  assert.match(render(v), /当前核心不支持，已保留选择，当前不加载/)
  assert.match(render(v), /data-plugin="user:local"\s+aria-checked="true"/)
  assert.deepEqual(config, before)
  togglePlugin(config, plugins, 'user:local')
  assert.match(render(v), /data-plugin="user:local"\s+aria-checked="false" disabled/)
  assert.throws(() => togglePlugin(config, plugins, 'user:local'))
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

test('shared shortcuts are reserved and a single-key adapter preserves a multi-key profile', () => {
  for (const key of ['F5','F6','F7','F8','F9','F10','BracketLeft','BracketRight']) {
    assert.equal(keyName(key, key), undefined)
  }
  assert.equal(keyName('F3', 'F3'), 'F3')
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

function updateFixture() {
  const v = fixture()
  v.tab = 'updates'
  v.update = {
    pending: true,
    info: { automatic: true, current: 'v0.1.9', latest: 'v0.1.10', versions: ['v0.1.10', 'v0.1.9', 'v0.1.8', 'v0.1.2'] },
  }
  return v
}

test('严格按三段版本号比较，镜像较旧、版本相同或标签无效时不升级', () => {
  for (const [latest, current] of [['v0.1.10', 'v0.1.9'], ['v0.10.0', 'v0.9.99'], ['v1.0.0', 'v0.99.99']]) {
    assert.equal(newer(latest, current), true)
    assert.equal(newer(current, latest), false)
    assert.equal(newer(current, current), false)
  }
  for (const tag of ['1.0.0', 'v1.0', 'v1.2.3-rc1', 'v01.0.1', 'v1.0.65536', '', 'v1.0.0<script>']) {
    assert.equal(newer(tag, 'v0.1.1'), false)
    assert.equal(newer('v2.0.0', tag), false)
  }
})

test('启动检查仅在自动更新开启、游戏退出且尚未尝试安装时安排升级', () => {
  const {update} = updateFixture()
  assert.equal(autoUpdateTarget(update, true, false), 'v0.1.10')
  assert.equal(autoUpdateTarget(update, false, false), undefined)
  assert.equal(autoUpdateTarget(update, true, true), undefined)
  for (const state of [{checking: true}, {installing: 'v0.1.8'}, {pending: false}, {info: undefined}]) {
    assert.equal(autoUpdateTarget({...update, ...state}, true, false), undefined)
  }
  for (const patch of [{automatic: false}, {latest: 'v0.1.9'}, {latest: 'v0.1.8'}]) {
    assert.equal(autoUpdateTarget({...update, info: {...update.info, ...patch}}, true, false), undefined)
  }
})

test('更新入口显示构建版本，回滚列表只展示旧版本，运行中不能安装或回滚', () => {
  const v = updateFixture()
  const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url)))
  const html = render(v)
  assert.ok(html.includes('<span>v' + version + '</span>'))
  assert.match(html, /发现新版本 v0\.1\.10/)
  assert.deepEqual([...html.matchAll(/data-action="rollback" value="([^"]+)"/g)].map(m => m[1]), ['v0.1.8', 'v0.1.2'])
  assert.doesNotMatch(html, /data-action="install-update"[^>]+disabled/)
  v.status.running = true
  const locked = render(v)
  for (const action of ['rollback','install-update']) assert.match(locked, new RegExp(`data-action="${action}"[^>]+disabled`))
  assert.match(locked, /游戏退出后自动安装/)
  assert.doesNotMatch(locked, /data-action="check-update"[^>]+disabled/)
  v.status.running = false
  v.update.installing = 'v0.1.8'
  const installing = render(v)
  assert.match(installing, /<aside inert>/)
  assert.match(installing, /<main inert>/)
  assert.match(installing, /正在检查更新清单 · Dayline v0\.1\.8/)
  assert.doesNotMatch(installing, /正在安装 Dayline/)
})

test('更新按实际字节显示进度和速度，校验、交接与取消期间不再允许取消', () => {
  const v = updateFixture()
  v.update.installing = 'v0.1.10'
  v.update.progress = { phase: 'downloading', downloaded: 1048576, total: 4194304, speed: 524288, retries: 1 }
  const html = render(v)
  assert.match(html, /正在下载 · Dayline v0\.1\.10/)
  assert.match(html, /<progress aria-label="下载进度" value="1048576" max="4194304">/)
  assert.match(html, /25%　1.0 MiB \/ 4.0 MiB　512.0 KiB\/s/)
  assert.match(html, /已重试 1 次/)
  assert.match(html, /data-action="cancel-update"/)
  v.update.progress.phase = 'checking'
  assert.match(render(v), /data-action="cancel-update"/)
  for (const [phase, title] of [['verifying','正在校验'], ['preparing', '正在准备安装'], ['cancelled', '正在取消更新']]) {
    v.update.progress.phase = phase
    const locked = render(v)
    assert.ok(locked.includes(title))
    assert.doesNotMatch(locked, /data-action="cancel-update"|512.0 KiB/)
  }
})

test('检查更新不锁住游戏，离线错误仅在更新页面显示，仍可切换自动更新', () => {
  const v = fixture()
  v.tab = 'home'
  v.update.checking = true
  assert.doesNotMatch(render(v), /data-action="play"[^>]+disabled|<main inert>/)
  v.update = {error: '检查更新失败<script>'}
  assert.doesNotMatch(render(v), /检查更新失败/)
  v.tab = 'updates'
  const offline = render(v)
  assert.match(offline, /检查更新失败&lt;script&gt;/)
  assert.match(offline, /data-action="automatic" aria-checked="true"/)
  assert.doesNotMatch(offline, /data-action="automatic"[^>]+disabled|data-action="install-update"/)
})

test('旧进度由用户确认导入，默认不出现入口，路径按文本显示', () => {
  const v = fixture()
  v.tab = 'saves'
  assert.doesNotMatch(render(v), /previous-saves/)
  v.boot.previousSaves = ['D:/A&B/old/data']
  assert.match(render(v), /D:\/A&amp;B\/old\/data/)
  assert.match(render(v), /data-action="previous-saves" value="0">/)
  assert.match(render(v), /导入为共享存档/)
  assert.match(render(v), /data-action="backup"[^>]+disabled/)
  v.status.running = true
  assert.match(render(v), /data-action="previous-saves" value="0" disabled>/)
})

function saveConflictFixture() {
  const v = fixture()
  v.tab = 'saves'
  v.boot.saveChoices = [
    {id: 'vodka', name: 'VODKA', modified: 1700000000, bytes: 1048576, path: 'D:/vodka/data'},
    {id: 'larp', name: 'LARP', modified: 0, bytes: 1536, path: 'D:/旧版 <进度>/larp/data'},
  ]
  return v
}

test('内置核心旧存档不同时须先选择，未确认时可查看来源，不导入或启动', () => {
  const v = saveConflictFixture()
  v.boot.previousSaves = ['D:/bogdy/data']
  const before = structuredClone(v.boot)
  const page = render(v)
  assert.match(page, /VODKA、LARP 和 Kovak 共用一份游戏进度/)
  assert.match(page, /所有原存档都会保留/)
  assert.match(page, /最近修改 2023.*1.0 MiB/)
  assert.match(page, /最近修改 未知 · 1.5 KiB/)
  assert.match(page, /旧版 &lt;进度&gt;/)
  assert.doesNotMatch(page, /<进度>|previous-saves/)
  for (const action of ['saves', 'backup', 'play']) {
    assert.match(page, new RegExp(`data-action="${action}"[^>]*disabled`))
  }
  for (const action of ['choose-saves', 'open-save-source']) {
    const buttons = [...page.matchAll(new RegExp(`data-action="${action}" value="([^"]+)"(?![^>]*disabled)`, 'g'))]
    assert.deepEqual(buttons.map(b => b[1]), ['vodka', 'larp'])
  }
  for (const tab of ['home', 'settings', 'mods', 'logs']) {
    v.tab = tab
    const html = render(v)
    assert.match(html, /data-action="select-progress"[^>]*title="选择共享存档"/)
    assert.doesNotMatch(html, /data-action="play"/)
  }
  assert.deepEqual(v.boot, before)
})

test('预编译时不可操作旧存档，运行中始终能停止游戏', () => {
  const v = saveConflictFixture()
  v.status.precompile = {active:true}
  const html = render(v)
  assert.equal(html.match(/data-action="choose-saves"[^>]*disabled/g)?.length, 2)
  assert.equal(html.match(/data-action="open-save-source"[^>]*disabled/g)?.length, 2)
  v.status.precompile = null
  v.status.running = true
  assert.match(render(v), /data-action="stop"(?![^>]*disabled)/)
})

test('已有共享进度时三个内置核心都能直接开始和备份，禁止重复导入', () => {
  const v = fixture()
  v.boot.hasSaves = true
  v.boot.migratedFrom = 'VODKA'
  v.boot.previousSaves = ['D:/bogdy/data']
  v.tab = 'saves'
  for (const {id} of cores) {
    v.boot.config.core = id
    const html = render(v)
    assert.match(html, /共享存档目录/)
    assert.match(html, /data-action="saves"[^>]+disabled/)
    assert.match(html, /data-action="play"(?![^>]*disabled)/)
    assert.match(html, /data-action="backup"(?![^>]*disabled)/)
    assert.doesNotMatch(html, /previous-saves|choose-saves|select-progress/)
  }
})

test('外部核心保持独立存档，可导入旧版进度', () => {
  const v = fixture()
  v.tab = 'saves'
  v.boot.cores = [...cores, {...cores[0], id:'local-vodka', name:'本地 VODKA'}]
  v.boot.config.core = 'local-vodka'
  v.boot.sharedSaves = false
  v.boot.previousSaves = ['D:/bogdy/data']
  const html = render(v)
  assert.match(html, /本地 VODKA · 独立存档/)
  assert.match(html, /导入到当前核心/)
  assert.doesNotMatch(html, /共享存档|select-progress/)
})

test('存档读取失败时显示原始错误，允许重新读取，禁止覆盖和启动', () => {
  const v = saveConflictFixture()
  v.boot.saveError = '文件 <abc> 被占用'
  v.boot.previousSaves = ['D:/bogdy/data']
  const html = render(v)
  assert.match(html, /文件 &lt;abc&gt; 被占用/)
  assert.match(html, /data-action="retry-saves"(?![^>]*disabled)/)
  assert.doesNotMatch(html, /previous-saves|choose-saves|还没有存档/)
  for (const action of ['saves','backup','play']) assert.match(html, new RegExp(`data-action="${action}"[^>]+disabled`))
  v.tab = 'home'
  assert.match(render(v), /检查存档/)
  v.boot.saveError = null
  assert.match(render(v), /选择共享存档/)
})

test('两个修改器分别选择菜单键，默认 F4，切换核心和开关不改变键位', () => {
  const v = modFixture()
  const {config} = v.boot
  const html = render(v)
  assert.equal(html.match(/data-select="trainer-/g)?.length, 2)
  assert.equal(html.match(/value="F4"\s+selected>F4（默认）/g)?.length, 2)
  const options = id => [...html.split('data-select="trainer-' + id + '"')[1].split('</select>')[0].matchAll(/option value="([^"]+)"/g)].map(m => m[1])
  assert.deepEqual(options('kerosene'), ['F4','PageUp','PageDown','End','Pause','ScrollLock'])
  assert.deepEqual(options('vicemenu'), ['F4','PageUp','PageDown','F1','F3','F12'])
  assignTrainerKey(config, 'kerosene', 'PageDown')
  assignTrainerKey(config, 'vicemenu', 'F12')
  assert.deepEqual(config.trainerKeys, {kerosene:'PageDown', vicemenu:'F12'})
  togglePlugin(config, v.boot.plugins, 'vicemenu')
  config.core = 'kovak'
  config.mods = false
  assert.match(render(v), /value="PageDown"\s+selected>Page Down/)
  assert.match(render(v), /value="F12"\s+selected>F12/)
  assert.deepEqual(config.profiles, {'默认':{}})
  assignTrainerKey(config, 'kerosene', 'F4')
  assert.deepEqual(config.trainerKeys, {kerosene:'F4', vicemenu:'F12'})
  for (const [id, key] of [['kerosene','F12'], ['vicemenu','End'], ['vicemenu','F10'], ['chaos','F4']]) {
    assert.throws(() => assignTrainerKey(config, id, key), /不支持/)
  }
  assert.deepEqual(config.trainerKeys, {kerosene:'F4', vicemenu:'F12'})
})

test('Garage 召车键默认沿用游戏设置，与 ViceMenu 菜单双向防止 F12 冲突', () => {
  const v = modFixture()
  const {config} = v.boot
  const garage = () => render(v).split('data-select="garage-key"')[1].split('</select>')[0]
  assert.match(garage(), /value=""\s+selected>沿用游戏设置/)
  assert.deepEqual([...garage().matchAll(/option value="([^"]*)"/g)].map(m => m[1]), ['', 'F11', 'F12', 'NUMPAD0', 'HOME', 'END'])
  assignGarageKey(config, 'F12')
  assert.match(render(v), /value="F12" disabled[^>]*>F12 · 召车键已用/)
  assert.throws(() => assignTrainerKey(config, 'vicemenu', 'F12'), /召唤收藏车/)
  assignGarageKey(config, '')
  assignTrainerKey(config, 'vicemenu', 'F12')
  assert.match(garage(), /value="F12" disabled/)
  assert.throws(() => assignGarageKey(config, 'F12'), /ViceMenu/)
  assert.throws(() => assignGarageKey(config, 'F4'), /不支持/)
  assert.equal(config.garageKey, '')
  v.status.running = true
  assert.match(garage(), /aria-label="召唤收藏车" disabled/)
})

test('游戏运行中或预编译时禁用两个修改器的菜单键', () => {
  const v = modFixture()
  v.status.running = true
  assert.equal(render(v).match(/data-select="trainer-[^"]+"[^>]*disabled/g)?.length, 2)
  v.status.running = false
  v.status.precompile = {active: true}
  assert.equal(render(v).match(/data-select="trainer-[^"]+"[^>]*disabled/g)?.length, 2)
})

test('Darner 预编译核心不参与离线预编译，使用独立存档与原生菜单提示', () => {
  const v = fixture()
  v.boot.cores = [...cores, { id: 'darner', base: 'darner', name: 'Darner', version: '2026.12.26.01', available: true, prebuilt: true }]
  v.boot.config.core = 'darner'
  v.boot.sharedSaves = false
  v.tab = 'home'
  const home = render(v)
  assert.match(home, /Darner 启动时自行预加载着色器与管线/)
  assert.match(home, /data-action="precompile"[^>]*disabled/)
  assert.doesNotMatch(home, /data-action="precompile-all"[^>]*disabled/)
  assert.match(home, /原生菜单 · 2026\.12\.26\.01/)
  v.tab = 'saves'
  assert.match(render(v), /Darner · 独立存档/)
  assert.match(render(v), /Darner 使用独立存档/)
  v.status.running = true
  v.tab = 'home'
  assert.match(render(v), /F1 \/ F10 打开 Darner 原生菜单/)
})
