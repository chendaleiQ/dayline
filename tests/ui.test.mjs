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
  assignValue, autoUpdateTarget, canSwitchProfile, editProfile, keyName, newer, replaceBinding, sessionLocked, supported, togglePlugin, valuesOf,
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
    update: {}, boot: { automatic: true, config, cores, plugins: [], dataDir: 'data', modsDir: 'mods' },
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

test('旧方案已移除的选项仅在选中时显示，不能重新选用，恢复默认后消失', () => {
  const v = fixture()
  v.changedOnly = true
  const values = valuesOf(v.boot.config)
  for (const { id: core } of cores) {
    v.boot.config.core = core
    for (const [resolution, rate, label] of [['3840x1600', '120', '120'], ['2560x1080', 'unlimited', '不限']]) {
      const old = { resolution, frame_rate: rate, ultrawide: 'auto', hdr: 'auto' }
      Object.assign(values, old)
      const html = render(v)
      assert.equal(html.match(/此值不支持，已保留/g)?.length, 4)
      assert.ok(html.includes(`value="${resolution}" disabled selected>${resolution.replace('x', ' × ')} · 不支持</option>`))
      for (const [id, text] of [['frame_rate', label], ['ultrawide', '自动'], ['hdr', '自动']]) {
        assert.match(html, new RegExp(`data-choice="${id}" value="${old[id]}"\\s+aria-pressed="true" disabled[^>]*>${text}</button>`))
      }
      assert.deepEqual(values, old)
      for (const def of visibleRows(v)) {
        assert.equal(supported(def, core, values[def.id]), false)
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
  assert.match(html, /默认进游戏时编译/)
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
  assert.match(end, /已保存的缓存可复用/)
  assert.match(end, /LARP &lt;失败&gt;/)
  assert.doesNotMatch(end, /<progress|cancel-precompile|data-action="play"[^>]*disabled/)
  assert.equal(autoUpdateTarget(v.update, true, sessionLocked(v.status)), 'v0.1.10')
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
  v.status.running = true
  assert.match(render(v), /data-action="previous-saves" value="0" disabled>/)
})

test('KR 菜单键可单独恢复，运行游戏或预编译时锁定', () => {
  const v = fixture()
  v.tab = 'mods'
  v.boot.plugins = [{ id: 'kerosene', name: 'KR', version: '1', enabled: true, compatible: true, description: 'F4' }]
  assert.match(render(v), /data-action="restore-kr-menu"[^>]*>\s*<span>恢复 F4 菜单键/)
  v.status.running = true
  assert.match(render(v), /data-action="restore-kr-menu"[^>]*disabled/)
  v.status.running = false
  v.status.precompile = {active: true}
  assert.match(render(v), /data-action="restore-kr-menu"[^>]*disabled/)
  v.boot.config.plugins.kerosene = false
  assert.doesNotMatch(render(v), /restore-kr-menu/)
})
