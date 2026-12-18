import { invoke, isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { mountTitlebar } from './titlebar'
import { open } from '@tauri-apps/plugin-dialog'
import catalog from '../catalog.json'
import { escapeHtml as e } from './icons'
import { captureKey, inputs, promptAction } from './inputs'
import { assignGarageKey, assignTrainerKey, assignValue, autoUpdateTarget, canSwitchProfile, editProfile, needsSaveChoice, newer, replaceBinding, sessionLocked, supported, togglePlugin, valuesOf, type Bootstrap, type Config, type Setting, type Status, type UpdateInfo, type UpdateProgress } from './model'
import { currentCore, groupNames, logsText, precompileProgress, render, tabs, transferStatus, updateLink, visibleRows, type Tab, type View } from './view'
import './style.css'

const root = document.querySelector<HTMLElement>('#app')!
const titlebar = document.querySelector<HTMLElement>('#titlebar')!
const definitions = catalog as Setting[]
const byId = new Map(definitions.map(def => [def.id, def]))
let view: View
let busy = false
let polling = false
let epoch = 0
let messageTimer: number | undefined

function message(text: unknown, error = false) {
  const box = document.getElementById('message')
  if (!box) return
  box.hidden = false
  box.classList.toggle('error', error)
  box.textContent = String(text)
  clearTimeout(messageTimer)
  messageTimer = window.setTimeout(() => { box.hidden = true }, error ? 8000 : 2800)
}

function draw(reset = false) {
  const page = document.querySelector('#page')
  const top = reset ? 0 : page?.scrollTop ?? 0
  const active = document.activeElement
  const focus = !reset && active instanceof HTMLElement && root.contains(active) ? active : null
  const cursor = focus instanceof HTMLInputElement ? focus.selectionStart : null
  const slot = focus ? [...root.querySelectorAll('button,select,input')].indexOf(focus) : -1
  document.documentElement.dataset.theme = view.boot.config.theme
  titlebar.inert = !!view.update.installing
  root.innerHTML = render(view)
  document.querySelector('#page')!.scrollTop = top
  root.querySelector('.cores [aria-pressed="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  if (reset && view.tab === 'logs') scrollLogs(true)
  if (focus) {
    const target = focus.id ? document.getElementById(focus.id) :
      [...root.querySelectorAll<HTMLElement>('button,select,input')].find(el =>
        el.tagName === focus.tagName && JSON.stringify(el.dataset) === JSON.stringify(focus.dataset) &&
        (!(el instanceof HTMLButtonElement && focus instanceof HTMLButtonElement) || el.value === focus.value))
    const next = target ?? (focus.closest('.precompile')
      ? root.querySelector<HTMLElement>('.precompile button:enabled')
      : root.querySelectorAll<HTMLElement>('button,select,input')[slot])
    next?.focus({preventScroll: true})
    if (next instanceof HTMLInputElement && cursor != null) next.setSelectionRange(cursor, cursor)
  }
}

function navigate(tab: Tab) {
  if (!view || busy) return
  Object.assign(view, {tab, query: '', changedOnly: false})
  draw(true)
  root.querySelector<HTMLElement>('[aria-current="page"]')?.focus({preventScroll: true})
}

function scrollLogs(force = false) {
  const box = document.getElementById('logs')
  if (!box) return
  const follow = force || box.scrollTop + box.clientHeight >= box.scrollHeight - 24
  const text = logsText(view.status)
  if (box.textContent !== text) box.textContent = text
  if (follow) box.scrollTop = box.scrollHeight
}

async function reload() {
  view.boot = await invoke<Bootstrap>('bootstrap')
}

async function checkGame() {
  const path = view.boot.config.gameDir
  view.invalidPath = ''
  if (path) {
    try { await invoke('validate_game', { path }) }
    catch (error) { view.invalidPath = String(error) }
  }
}

async function poll() {
  if (!view || busy || polling || document.hidden) return
  polling = true
  const ticket = epoch
  try {
    const status = await invoke<Status>('status')
    if (ticket !== epoch) return
    const previous = view.status
    const changed = status.revision !== previous.revision || status.running !== previous.running
    if (changed) {
      const boot = await invoke<Bootstrap>('bootstrap')
      if (ticket !== epoch) return
      view.boot = boot
    }
    view.status = status
    const task = status.precompile
    const redraw = changed || task?.active !== previous.precompile?.active || task?.stopping !== previous.precompile?.stopping
    if (redraw) draw()
    else if (task?.active && view.tab === 'home') {
      // Keep the cancel button and focused controls mounted as counts change.
      const progress = document.getElementById('precompile-progress')
      if (progress) progress.innerHTML = precompileProgress(task)
    }
    if (view.tab === 'logs') scrollLogs(redraw)
    const tag = autoUpdateTarget(view.update, view.boot.automatic, sessionLocked(status))
    if (tag && !document.hidden && !document.activeElement?.matches('input,select')) {
      void transaction(() => installUpdate(tag))
    }
  } catch (error) {
    if (ticket === epoch) message(error, true)
  } finally { polling = false }
}

async function transaction(task: () => Promise<void>) {
  if (busy) return
  busy = true
  epoch++
  root.setAttribute('aria-busy', 'true')
  try { await task() }
  catch (error) { message(error, true) }
  finally {
    // After a successful install the native updater is about to replace this process.
    if (!view.update.installing) {
      busy = false
      root.removeAttribute('aria-busy')
    }
  }
}

async function checkUpdate(startup = false) {
  const update = view.update
  if (update.checking || update.installing) return
  update.checking = true
  update.error = undefined
  if (view.tab === 'updates') draw()
  try {
    const info = await invoke<UpdateInfo>('check_update')
    update.info = info
    update.pending = (startup || update.pending) && view.boot.automatic && info.automatic && newer(info.latest, info.current)
  } catch (error) {
    update.pending = false
    update.error = '检查更新失败，请稍后重试。' + String(error)
  } finally {
    update.checking = false
    // Avoid replacing an active settings control when the background request finishes.
    if (view.tab === 'updates') draw()
    else {
      const link = root.querySelector('[data-tab="updates"]')
      if (link) link.outerHTML = updateLink(view)
    }
  }
}

let updateId = 0

function watchUpdate(id: number) {
  let active = true
  let timer = 0
  let sample = {time: performance.now(), bytes: 0}
  async function refresh() {
    const progress = await invoke<UpdateProgress | null>('update_progress', {id}).catch(() => null)
    if (!active) return
    if (progress) {
      const previous = view.update.progress
      const time = performance.now()
      if (progress.phase !== 'downloading') sample = {time, bytes: 0}
      else if (previous?.source !== progress.source || progress.downloaded < sample.bytes) {
        // A fallback can restart from zero or resume the previous download.
        sample = {time, bytes: progress.downloaded}
      } else if (time - sample.time >= 1000) {
        progress.speed = (progress.downloaded - sample.bytes) * 1000 / (time - sample.time)
        sample = {time, bytes: progress.downloaded}
      } else progress.speed = previous?.speed
      view.update.progress = progress
      // Keep the cancel button mounted between samples so a click cannot be lost.
      if (previous?.phase !== progress.phase) draw()
      else {
        const box = root.querySelector('.installing .transfer')
        if (box) box.innerHTML = transferStatus(view.update)
      }
    }
    timer = window.setTimeout(refresh, 300)
  }
  void refresh()
  return () => { active = false; clearTimeout(timer) }
}

async function installUpdate(tag: string) {
  const update = view.update
  const info = update.info
  if (!info || update.checking || update.installing || sessionLocked(view.status)) return
  const rollback = newer(info.current, tag) && info.versions.includes(tag)
  if (rollback) {
    const [confirmed] = await promptAction('回滚到 ' + tag + '？',
      'Dayline 将关闭自动更新，安装旧版本并重启。旧版本可能不支持部分新设置。', [['rollback', '回滚并重启']])
    if (confirmed !== 'rollback') return
  } else if (tag !== info.latest || !newer(tag, info.current)) return

  update.pending = false
  update.installing = tag
  update.error = undefined
  // The rest of the window is inert, but cancellation remains interactive.
  root.removeAttribute('aria-busy')
  draw()
  const id = ++updateId
  const result = invoke<boolean>('apply_update', {tag, id})
  const stopWatching = watchUpdate(id)
  try {
    if (await result) return
    update.installing = undefined
  } catch (error) {
    update.installing = undefined
    update.error = '更新失败。' + String(error)
    if (rollback) await reload().catch(() => {})
  } finally {
    stopWatching()
    update.progress = undefined
  }
  draw()
  if (!update.error) message('已取消更新，保留当前版本。')
  else if (view.tab !== 'updates') message(update.error, true)
}

async function save(edit: (config: Config) => void, refresh = false) {
  if (view.status.precompile?.active) throw Error('请在预编译结束后修改设置')
  if (view.status.running) throw Error('请在游戏内按 F10 修改设置')
  const next = structuredClone(view.boot.config)
  edit(next)
  await invoke('save_config', { config: next })
  view.boot.config = next
  if (refresh) await reload()
  draw()
}

async function chooseGame() {
  const path = await open({directory: true, multiple: false, title: '选择包含 game_scarlett_master.exe 的目录'})
  if (typeof path !== 'string') return
  await invoke('validate_game', {path})
  await save(config => { config.gameDir = path })
  view.invalidPath = ''
  draw()
}

async function profiles() {
  const {profile, profiles} = view.boot.config
  const actions: [string,string][] = [['copy','复制为新方案'],['rename','重命名']]
  if (Object.keys(profiles).length > 1) actions.push(['delete','删除'])
  const [action, name] = await promptAction('管理设置方案', '当前方案为「' + profile + '」。输入名称后选择操作。', actions, profile)
  if (action !== 'copy' && action !== 'rename' && action !== 'delete') return
  if (action === 'rename' && name.trim() === profile) return
  if (action === 'delete') {
    const [yes] = await promptAction('删除方案', '确定删除「' + profile + '」及其全部设置？', [['delete','删除']])
    if (!yes) return
  }
  await save(config => editProfile(config, action, name))
}

async function importProgress(path: string) {
  const target = view.boot.sharedSaves ? '内置核心共用的目录' : `${currentCore(view)?.name} 的独立目录`
  const [confirmed] = await promptAction('确认导入', `将「${path}」的存档复制到${target}「${view.boot.dataDir}」。保留原存档，目标已有进度时会停止。`, [['confirm', '导入存档']])
  if (!confirmed) return
  await invoke('import_saves', {path})
  await reload()
  draw()
  message(view.boot.sharedSaves ? '存档已导入，三个内置核心都可继续此进度。' : '存档已导入当前核心。')
}

async function saveSource(id: string, openOnly: boolean) {
  if (sessionLocked(view.status) || !needsSaveChoice(view.boot)) return
  const source = view.boot.saveChoices.find(choice => choice.id === id)
  if (!source) return
  if (openOnly) return invoke<void>('open_save_source', {id})
  const [confirmed] = await promptAction(`选用 ${source.name} 的进度？`,
    '复制后，三个内置核心都从这份进度继续。所有原存档和备份都会保留，不会合并进度。',
    [['choose', '确认选用']])
  if (!confirmed) return
  try {
    view.boot = await invoke<Bootstrap>('choose_saves', {id})
  } catch (error) {
    // A source may have changed, or another instance may have chosen first.
    view.boot.saveError = String(error)
    draw(true)
    return
  }
  draw(true)
  message(`已将 ${source.name} 的进度复制为共享存档，原存档已保留。`)
}

async function perform(name: string) {
  const {config} = view.boot
  if (name.startsWith('open-')) return invoke<void>('open_folder', {kind: name.slice(5)})
  switch (name) {
    case 'automatic': {
      const enabled = !view.boot.automatic
      await invoke('set_auto_update', {enabled})
      view.boot.automatic = enabled
      if (!enabled) view.update.pending = false
      draw()
      return
    }
    case 'install-update': return installUpdate(view.update.info?.latest ?? '')
    case 'game': return chooseGame()
    case 'theme': return save(c => { c.theme = c.theme === 'dark' ? 'light' : 'dark' })
    case 'profiles': return profiles()
    case 'retry-saves':
      await reload()
      draw(true)
      return
    case 'skipIntro': case 'mods': return save(c => { c[name] = !c[name] })
    case 'saves': {
      const [pick] = await promptAction('导入本地存档', '请选择包含 7952987A 子目录的原 data 文件夹。只复制存档，不覆盖已有进度。', [['choose', '选择目录']])
      if (!pick) return
      const path = await open({directory: true, multiple: false, title: '选择原 data 文件夹'})
      if (typeof path !== 'string') return
      return importProgress(path)
    }
    case 'backup': {
      const location = await invoke<string>('backup')
      message('备份已保存到 ' + location)
      await invoke('open_folder', {kind: 'backups'})
      return
    }
    case 'copy':
      await navigator.clipboard.writeText(logsText(view.status))
      message('已复制日志')
      return
    case 'import': case 'plugin': {
      const plugin = name === 'plugin'
      const title = plugin ? '导入插件目录' : '添加本地核心'
      const body = plugin ? '选择含 .asi 或 .dll 及所需资源的目录。插件将以关闭状态导入。' : '支持的文件名为 vodka.exe、larp.exe 和 kovak.exe。'
      const [yes] = await promptAction(title, body + '原生程序可以访问本机文件，请只选择可信来源。', [['pick','选择文件' + (plugin ? '夹' : '')]])
      if (!yes) return
      const path = await open({title, directory: plugin, multiple: false, filters: plugin ? undefined : [{name:'可执行程序',extensions:['exe']}]})
      if (typeof path !== 'string') return
      await invoke(plugin ? 'import_plugin' : 'import_core', {path})
      await reload()
      draw()
      message(plugin ? '已导入插件，请按需启用' : '已添加本地核心')
      return
    }
    case 'precompile': case 'precompile-all':
      view.status = await invoke<Status>('start_precompile', {all: name === 'precompile-all'})
      draw()
      return
    case 'cancel-precompile':
      view.status = await invoke<Status>('cancel_precompile')
      draw()
      return
    case 'play':
      if (!config.gameDir || view.invalidPath) return chooseGame()
      await invoke('play', {config})
      view.status.running = true
      draw()
      return
    case 'stop':
      if (await invoke<boolean>('stop', {force: false})) {
        const [force] = await promptAction('游戏还在运行', '强制结束可能丢失未保存的进度，部分核心下次会进入安全模式。', [['delete','强制结束']])
        if (force) await invoke('stop', {force: true})
      } else {
        message('已请求退出。如果 10 秒后仍未退出，可再次点击停止游戏。')
      }
      return
    case 'reset': {
      const rows = visibleRows(view)
      const [yes] = await promptAction('恢复默认设置', '仅重置当前显示的 ' + rows.length + ' 项。所有核心共用这份设置。', [['reset','恢复默认']])
      if (yes) await save(c => { for (const def of rows) delete valuesOf(c)[def.id] })
    }
  }
}

async function changeValue(def: Setting, value: string) {
  const core = currentCore(view)
  if (!core || !supported(def, core.base, value)) throw Error('当前核心不支持此设置')
  await save(config => assignValue(config, def, value))
}

async function onButton(button: HTMLButtonElement) {
  const {core, choice, plugin, reset, bind, unbind, index, action} = button.dataset
  if (core) {
    if (core === view.boot.config.core) return
    await save(config => { config.core = core }, true)
  } else if (plugin) {
    await save(c => togglePlugin(c, view.boot.plugins, plugin))
  } else if (choice) await changeValue(byId.get(choice)!, button.value)
  else if (reset) await save(config => { delete valuesOf(config)[reset] })
  else if (bind || unbind) {
    const def = byId.get((bind ?? unbind)!)!
    const token = bind ? await captureKey(def.label) : ''
    if (bind && !token) return
    const current = valuesOf(view.boot.config)[def.id] ?? def.default
    const single = !!def[currentCore(view)!.base]?.single
    const next = replaceBinding(current, Number(index), token, single)
    if (next !== current) await changeValue(def, next)
  } else if (action === 'choose-saves' || action === 'open-save-source') {
    await saveSource(button.value, action === 'open-save-source')
  } else if (action === 'previous-saves') {
    const path = view.boot.previousSaves?.[Number(button.value)]
    if (path) await importProgress(path)
  } else if (action === 'rollback') await installUpdate(button.value)
  else if (action) await perform(action)
}

root.addEventListener('click', event => {
  if (!(event.target instanceof Element)) return
  const button = event.target.closest('button')
  if (!button || button.disabled) return
  const {tab, group, action} = button.dataset
  if (action === 'cancel-update' && view.update.installing) {
    button.disabled = true
    void invoke<boolean>('cancel_update', {id: updateId}).catch(() => { button.disabled = false })
    return
  }
  if (busy) return
  if (action === 'check-update') { void checkUpdate(); return }
  if (action === 'retry') { void start(); return }
  if (action === 'select-progress') return navigate('saves')
  if (tab || action === 'all') return navigate((tab ?? 'settings') as Tab)
  if (group) {
    Object.assign(view, {group, changedOnly:false, query:''})
    draw()
    document.querySelector('#page')!.scrollTop = 0
  } else if (action === 'changed') {
    view.changedOnly = !view.changedOnly
    draw()
  } else void transaction(() => onButton(button))
})

root.addEventListener('input', event => {
  if (event.target instanceof HTMLInputElement && event.target.id === 'search') {
    view.query = event.target.value
    if (!(event as InputEvent).isComposing) {
      draw()
      document.querySelector('#page')!.scrollTop = 0
    }
  }
})
root.addEventListener('change', event => {
  const target = event.target
  if (!(target instanceof HTMLSelectElement)) return
  const {select} = target.dataset
  if (busy) { draw(); return }
  if (select === 'profile' && !canSwitchProfile(view.boot.config, target.value)) {
    if (target.value !== view.boot.config.profile) draw()
    return
  }
  void transaction(async () => {
    try {
      if (select === 'profile') await save(config => { config.profile = target.value })
      else if (select === 'garage-key') await save(config => assignGarageKey(config, target.value))
      else if (select?.startsWith('trainer-')) await save(config => assignTrainerKey(config, select.slice(8), target.value))
      else if (select) await changeValue(byId.get(select)!, target.value)
    } catch (error) { draw(); throw error }
  })
})

async function start() {
  root.innerHTML = '<div class="startup">正在加载设置…</div>'
  try {
    const status = await invoke<Status>('status')
    const boot = await invoke<Bootstrap>('bootstrap')
    view = {boot, status, update: {}, catalog: definitions, tab:'home', group:'', query:'', invalidPath:'', changedOnly:false, pad:false}
    view.group = groupNames(view)[0]
    await checkGame()
    draw()
    if (boot.migratedFrom) message(`已将 ${boot.migratedFrom} 的进度复制为共享存档，原存档已保留。`)
    else if (boot.previousSaves?.length && !boot.hasSaves && !boot.saveError && !needsSaveChoice(boot)) message('找到旧版存档，可在「存档管理」中导入。')
    inputs(i => navigate(tabs[i][0]), delta => {
      const index = tabs.findIndex(([tab]) => view.tab === tab)
      navigate(tabs[(index + delta + tabs.length) % tabs.length][0])
    }, active => { view.pad = active; draw() })
    window.setInterval(poll, 900)
    window.addEventListener('focus', poll)
    void checkUpdate(true)
  } catch (error) {
    root.innerHTML = `<div class="startup"><h1>未能加载启动器</h1><p>${e(error)}</p><button data-action="retry">重试</button></div>`
  }
}
if (isTauri()) mountTitlebar(titlebar, getCurrentWindow(), error => message(error, true))
void start()
