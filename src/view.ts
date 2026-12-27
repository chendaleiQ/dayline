import { version } from '../package.json'
import sunrise from './dayline.svg?raw'
import { escapeHtml as e, icon, type Icon } from './icons'
import { keycap, keyLabel } from './keycaps'
import { garageKeys, matches, needsSaveChoice, newer, requiresTrainer, sessionLocked, splitKeys, supported, trainerMenuKeys, trainers, valuesOf, type Bootstrap, type Precompile, type SaveChoice, type Setting, type Status, type UpdateState } from './model'

export const tabs = [
  ['home', '启动游戏'], ['settings', '游戏设置'], ['keyboard', '按键绑定'],
  ['mods', '模组管理'], ['saves', '存档管理'], ['logs', '运行日志'], ['updates', '版本更新'],
] as const
export type Tab = typeof tabs[number][0]
export interface View {
  boot: Bootstrap
  status: Status
  catalog: Setting[]
  tab: Tab
  group: string
  query: string
  changedOnly: boolean
  invalidPath: string
  pad: boolean
  update: UpdateState
}

function button(action: string, label: string, glyph?: Icon, disabled = false, cls = '') {
  return `<button type="button" data-action="${action}" class="${cls}" ${disabled ? 'disabled' : ''} title="${e(label)}">
    ${glyph ? icon(glyph) : ''}<span>${e(label)}</span></button>`
}

function select(name: string, label: string, current: string, options: {value: string; label: string; disabled?: boolean | string}[], disabled: boolean) {
  return `<label class="select"><select data-select="${e(name)}" aria-label="${e(label)}" ${disabled ? 'disabled' : ''}>
    ${options.map(o => `<option value="${e(o.value)}" ${o.disabled ? 'disabled' : ''} ${o.value === current ? 'selected' : ''}>${e(o.label)}${o.disabled ? ' · ' + (typeof o.disabled === 'string' ? e(o.disabled) : '不支持') : ''}</option>`).join('')}
  </select>${icon('down')}</label>`
}

function profile(view: View) {
  const { config } = view.boot
  const locked = sessionLocked(view.status)
  const names = Object.keys(config.profiles).map(value => ({ value, label: value }))
  return `<div class="profile"><small>设置方案</small>
    ${select('profile', '设置方案', config.profile, names, locked)}
    ${button('profiles', '管理方案', 'edit', locked, 'square')}</div>`
}

function contour() {
  // A small line illustration drawn in the current theme's accent.
  const lines = Array.from({ length: 34 }, (_, i) => {
    const y = 66 + i * 3
    const crest = 20 - Math.sin(i / 18) * 16 + i * 2.7
    return `<path d="M0 ${y} Q80 ${y - i} 159 ${y + 3} T315 ${y - 13 + i} C410 ${y + 5} 447 ${crest} 522 ${crest} S655 ${y + 6} 733 ${y - 21 - i * 1.4} T920 ${y}"/>`
  })
  return `<svg class="contour" aria-hidden="true" viewBox="0 0 830 128" preserveAspectRatio="none"
    fill="none" stroke="currentColor" stroke-width=".8">${lines.join('')}</svg>`
}

export function currentCore(view: View) {
  return view.boot.cores.find(core => core.id === view.boot.config.core)
}

export function precompileProgress(task: Precompile) {
  const { core, current, total, stage, count, done, elapsed, results } = task
  const summary = results.map(line => `<p>${e(line)}</p>`).join('')
  if (!task.active) return `<strong>${e(stage)}</strong>${summary}`
  const order = total > 1 && current > 0 ? `（${current}/${total}）` : ''
  const amount = count > 0 ? `${done} / ${count} · ` : done > 0 ? `已处理 ${done} 项 · ` : ''
  const time = elapsed >= 60 ? `${Math.floor(elapsed / 60)} 分 ${elapsed % 60} 秒` : `${elapsed} 秒`
  return `<strong>${e(core)}${order}${core ? ' · ' : ''}${e(stage)}</strong>
    <small>${amount}本阶段已用 ${time}</small>
    <progress aria-label="当前阶段进度" ${count > 0 ? `value="${done}" max="${count}"` : ''}></progress>${summary}`
}

function precompile(view: View) {
  const task = view.status.precompile
  const core = currentCore(view)
  const locked = view.status.running || !view.boot.config.gameDir || !!view.invalidPath
  const local = core?.id !== core?.base
  const prebuilt = !!core?.prebuilt
  const available = view.boot.cores.some(c => c.id === c.base && !c.prebuilt && c.available)
  return `<div class="row precompile">
    <div class="info">
      ${task?.active ? '' : `<strong>着色器与管线预编译</strong> <small>可选</small>
        <p>“全部”会依次处理三个核心。管线只按本机记录预编译，新场景仍可能补编。</p>
        ${local ? '<p>仅支持内置核心。</p>' : prebuilt ? '<p>Darner 启动时自行预加载着色器与管线，无需在此预编译。</p>' : ''}`}
      ${task ? `<div id="precompile-progress">${precompileProgress(task)}</div>` : ''}
    </div>
    <div class="actions">${task?.active
      ? button('cancel-precompile', task.stopping ? '正在取消…' : '取消预编译', undefined, task.stopping)
      : button('precompile', '预编译当前核心', undefined, locked || local || prebuilt || !core?.available)
        + button('precompile-all', '预编译全部内置核心', undefined, locked || !available)}
    </div></div>`
}

function home(view: View) {
  const { config } = view.boot
  const running = view.status.running
  const locked = sessionLocked(view.status)
  const ids = ['console', 'resolution', 'upscaler', 'upscaler_mode', 'frame_generation', 'frame_generator', 'frame_rate']
  const quick = ids.map(id => view.catalog.find(d => d.id === id)).filter((d): d is Setting => !!d)
  const core = currentCore(view)
  const title = view.status.precompile?.active ? '正在预编译' : running ? '游戏运行中'
    : view.boot.saveError ? '无法读取存档' : needsSaveChoice(view.boot) ? '发现多份不同的游戏进度'
    : view.invalidPath ? '检查游戏目录' : !config.gameDir ? '选择游戏目录'
    : !core?.available ? '请选择已安装的核心' : '准备就绪'
  const detail = running ? (core?.base === 'darner' ? '按 F1 / F10 打开 Darner 原生菜单，F3 查看统计' : 'F9 查看性能，F10 调整设置')
    : view.invalidPath || config.gameDir || '选择包含 game_scarlett_master.exe 的文件夹'
  return `<div class="hero">${contour()}
    <div class="hero-text"><h2>${title}</h2><p title="${e(detail)}">${icon('folder')}<bdi>${e(detail)}</bdi></p></div>
    ${button('game', config.gameDir ? '更改目录' : '选择目录', 'folder', locked)}
  </div>
  ${precompile(view)}
  <div class="heading"><h2>快捷设置</h2>${button('all', '全部设置', 'right', false, 'link next')}</div>
  <div class="rows quick">${quick.map(d => settingRow(view, d, true)).join('')}
    ${toggle('skipIntro', '跳过开场动画', config.skipIntro, locked)}
  </div>`
}

function toggle(field: string, label: string, checked: boolean, disabled: boolean, hint = '') {
  return `<div class="row"><div class="info"><strong>${e(label)}</strong>${hint ? `<p>${e(hint)}</p>` : ''}</div>
    <button class="toggle" role="switch" aria-label="${e(label)}"
    data-action="${e(field)}" aria-checked="${checked}" ${disabled ? 'disabled' : ''}></button></div>`
}

function keyButtons(def: Setting, value: string, single: boolean, locked: boolean) {
  const keys = splitKeys(value)
  return `<div class="keys">${keys.map((token, index) => {
    const label = keyLabel(token)
    const inactive = single && index > 0
    const title = (label === token ? label : `${label}（${token}）`) + (inactive ? ' · 当前核心不使用此键' : '')
    const remove = '移除 ' + label + (single && !index && keys.length > 1 ? '，下一键将生效' : '')
    return `<span class="key"><button data-bind="${e(def.id)}" data-index="${index}" aria-label="${e(def.label + ' · ' + label)}" title="${e(title)}" ${locked || inactive ? 'disabled' : ''}>${keycap(token)}</button>
     <button data-unbind="${e(def.id)}" data-index="${index}" title="${e(remove)}" ${locked ? 'disabled' : ''}>${icon('close')}</button></span>`
  }).join('')}
    <button data-bind="${e(def.id)}" data-index="${keys.length}" class="add-key" aria-label="${keys.length ? '添加' : '绑定'} · ${e(def.label)}" ${locked || (keys.length && single) ? 'disabled' : ''}
      ${keys.length && single ? 'title="当前核心仅支持单键"' : ''}>${icon('plus')}${keys.length ? '添加' : '绑定'}</button>
  </div>`
}

function genericKeyDescription(def: Setting) {
  return def.kind === 'key' && def.description === '设置“' + def.label + '”的键盘或鼠标按键。'
}

function settingRow(view: View, def: Setting, quick = false) {
  const { config } = view.boot
  const value = valuesOf(config)[def.id] ?? def.default
  const base = currentCore(view)?.base ?? 'vodka'
  const mapping = def[base]
  const disabled = sessionLocked(view.status) || !mapping
  const options = def.choices.map(o => ({ ...o, disabled: !supported(def, base, o.value) }))
  const legacy = def.kind === 'choice' && !options.some(o => o.value === value)
  if (legacy) {
    const label = value === 'auto' ? '自动' : value === 'unlimited' ? '不限' : value.replace(/^(\d+)x(\d+)$/, '$1 × $2')
    options.unshift({ value, label, disabled: true })
  }
  const warning = !mapping && !legacy ? '当前核心不支持'
    : mapping?.single && value.includes(',') ? '当前核心只使用第一个键，移除后下一键生效'
    : legacy || !supported(def, base, value) ? '此值不支持，已保留' : ''
  const segmented = (options.length <= 4 && options.every(o => o.label.length <= 9)) ||
    ['frame_rate', 'frame_generation', 'upscaler', 'frame_generator'].includes(def.id)
  const description = genericKeyDescription(def)
    ? '默认按键 · ' + (splitKeys(def.default).map(keyLabel).join('、') || '未绑定') : def.description
  const control = def.kind === 'key' ? keyButtons(def, value, !!mapping?.single, disabled)
    : segmented && options.length
    ? `<div class="segments" role="group" aria-label="${e(def.label)}">${options.map(o => `<button data-choice="${e(def.id)}" value="${e(o.value)}"
          aria-pressed="${o.value === value}" ${disabled || o.disabled ? 'disabled' : ''} title="${e(o.label)}${o.disabled ? ' · 当前核心不支持' : ''}">${e(o.label.replace(/ FPS$/, '').replace(/^(\d+)x$/, '$1×'))}</button>`).join('')}</div>`
    : select(def.id, def.label, value, options, disabled)
  return `<div class="row ${mapping ? '' : 'unavailable'}">
    <div class="info"><strong>${e(def.label)}</strong>${value !== def.default ? '<i class="changed" title="已更改"></i>' : ''}
      ${warning ? `<small class="warning">${warning}</small>` : ''}
      ${!quick && description ? `<p>${e(description)}</p>` : ''}</div>
    <div class="control">
      ${!quick && value !== def.default ? `<button data-reset="${e(def.id)}" class="square plain" title="恢复默认" ${disabled ? 'disabled' : ''}>${icon('back')}</button>` : ''}
      ${control}
    </div>
  </div>`
}

export function groupNames(view: View) {
  return [...new Set(view.catalog.filter(d => d.kind === 'choice').map(d => d.group))]
}

export function visibleRows(view: View) {
  const values = valuesOf(view.boot.config)
  const inKeys = view.tab === 'keyboard'
  return view.catalog.filter(d => {
    if (inKeys !== (d.kind === 'key')) return false
    if (view.changedOnly && (values[d.id] ?? d.default) === d.default) return false
    if (!inKeys && !view.query.trim() && !view.changedOnly && d.group !== view.group) return false
    if (!inKeys || !view.query.trim()) return matches(d, view.query)
    const value = values[d.id] ?? d.default
    const labels = splitKeys(value).map(keyLabel).join(' ') || '未绑定'
    return matches(d, view.query, [genericKeyDescription(d) ? '' : d.description, value, labels, labels.replaceAll(' ', '')].join(' '))
  })
}

function settings(view: View) {
  const keys = view.tab === 'keyboard'
  const rows = visibleRows(view)
  const groups = groupNames(view)
  const filtered = view.query.trim() || view.changedOnly
  const body = rows.map((row, i) => `${filtered && rows[i-1]?.group !== row.group ? `<h3>${e(row.group)}</h3>` : ''}${settingRow(view, row)}`).join('')
  return `<div class="tools">
    <label class="search">${icon('search')}<input type="search" id="search" autocomplete="off" value="${e(view.query)}"
      placeholder="${keys ? '搜索动作或按键' : '搜索全部设置'}" aria-label="搜索"><kbd>Ctrl K</kbd></label>
    <button data-action="changed" aria-pressed="${view.changedOnly}">仅看已改</button>
    ${button('reset', '恢复默认', 'back', sessionLocked(view.status) || !rows.length)}
  </div>
  ${keys ? '<p class="hint">点击按键重新绑定，点击 × 移除。录入时按 Esc 取消。</p>' :
    `<div class="categories">${groups.map(group => `<button data-group="${e(group)}" aria-pressed="${!filtered && group === view.group}">${e(group)}</button>`).join('')}</div>`}
  <div class="rows">${body || '<p class="empty">没有符合条件的项目</p>'}</div>`
}

function folder(kind: string, label: string, path: string) {
  return `<div class="row"><div class="info"><strong>${label}</strong><p class="path">${e(path)}</p></div>
    ${button('open-' + kind, '打开文件夹', 'folder')}</div>`
}

export function logsText(status: Status) {
  return status.logs.join('\n') || '暂无运行记录'
}

function mods(view: View) {
  const { config, plugins, modsDir } = view.boot
  const locked = sessionLocked(view.status)
  function menuKey(id: string, name: string) {
    if (id === 'garage') {
      const options = garageKeys.map(value => ({
        value, label: value === 'NUMPAD0' ? '小键盘 0' : value || '沿用游戏设置',
        disabled: value && value === config.trainerKeys?.vicemenu ? 'ViceMenu 已用' : false,
      }))
      return `<div class="actions trainer-menu"><small>召车键</small>
        ${select('garage-key', '召唤收藏车', config.garageKey ?? '', options, locked)}</div>`
    }
    const options = trainerMenuKeys[id].map(value => ({
      value, label: value === 'F4' ? 'F4（默认）' : value.replace(/(Page|Scroll)/, '$1 '),
      disabled: id === 'vicemenu' && value === config.garageKey ? '召车键已用' : false,
    }))
    return `<div class="actions trainer-menu"><small>菜单键</small>
      ${select('trainer-' + id, name + ' 菜单键', config.trainerKeys?.[id] ?? 'F4', options, locked)}</div>`
  }
  function group(label: string, hint: string, entries: Bootstrap['plugins']) {
    if (!entries.length) return ''
    return `<div class="heading"><h2>${label}</h2><small>${hint}</small></div>
      <div class="rows">${entries.map(plugin => {
        const { id, name } = plugin
        const selected = config.plugins[id] ?? plugin.enabled
        const ownerId = requiresTrainer.get(id)
        const owner = plugins.find(p => p.id === ownerId)
        const reason = !plugin.compatible ? '当前核心不支持'
          : ownerId && !owner?.compatible ? '所需修改器不可用' : ''
        const warning = reason && (reason + (selected ? '，已保留选择，当前不加载' : ''))
        return `<div class="row"><div class="info"><strong>${e(name)}</strong> <small>${e(plugin.version)}</small>
          ${owner ? `<small class="requires">依赖 ${e(owner.name)}</small>` : ''}
          ${warning ? `<small class="warning">${warning}</small>` : ''}
          <p>${e(plugin.description)}${id === 'garage' && !config.garageKey ? '召唤收藏车默认按 F11。' : ''}</p></div>
          ${trainers.has(id) || id === 'garage' ? menuKey(id, name) : ''}
          <button role="switch" class="toggle" aria-label="${e(name)}" data-plugin="${e(id)}"
            aria-checked="${selected}" ${locked || (reason && !selected) ? 'disabled' : ''}></button></div>`
      }).join('')}</div>`
  }
  return `<div class="mods">
    <div class="heading"><h2>本地模组</h2><div class="actions">${button('open-mods', '打开目录', 'folder')}${button('plugin', '导入插件目录', 'plus', locked)}</div></div>
    <div class="rows"><div class="row">
      <div class="info"><strong>启用模组</strong>
        ${!config.mods ? '<small class="warning">已全部停用，保留下方选择</small>' : '<small>下次启动生效</small>'}
        <p class="path">${e(modsDir)}</p></div>
      <button class="toggle" role="switch" aria-label="启用模组" data-action="mods" aria-checked="${config.mods}" ${locked ? 'disabled' : ''}></button>
    </div></div>
    ${group('修改器', '最多启用一个，也可全部关闭。菜单键对所有核心生效', plugins.filter(p => trainers.has(p.id)))}
    ${group('扩展插件', '启用时自动切换修改器，关闭修改器会停用对应扩展', plugins.filter(p => requiresTrainer.has(p.id)))}
    ${group('其他插件', '下次启动生效', plugins.filter(p => !trainers.has(p.id) && !requiresTrainer.has(p.id)))}
    ${!plugins.length ? '<p class="empty">暂无插件，可从本地目录导入。</p>' : ''}
  </div>`
}

export function updateLink(view: View) {
  const info = view.update.info
  const available = info && newer(info.latest, info.current)
  const title = available ? '可更新至 ' + info.latest : '版本更新'
  return `<button data-tab="updates" aria-label="${e(title)}" title="${e(title)}" aria-current="${view.tab === 'updates' ? 'page' : 'false'}"
    class="${available ? 'available' : ''}">${icon('refresh')}<span>v${e(version)}</span></button>`
}

function byteSize(bytes: number) {
  if (bytes >= 1024 * 1024) return (bytes / 1024 / 1024).toFixed(1) + ' MiB'
  if (bytes >= 1024) return (bytes / 1024).toFixed(1) + ' KiB'
  return Math.round(bytes) + ' B'
}

export function transferStatus(update: UpdateState) {
  const p = update.progress
  const phase = p?.phase ?? 'checking'
  const title = {
    checking: '正在检查更新清单', downloading: '正在下载', verifying: '正在校验',
    preparing: '正在准备安装', cancelled: '正在取消更新',
  }[phase]
  const heading = `<h2>${title} · Dayline ${e(update.installing)}</h2>`
  if (p?.phase === 'downloading' && p.total > 0) {
    const percent = Math.floor(p.downloaded * 1000 / p.total) / 10
    const speed = p.speed == null ? '正在测速…' : byteSize(p.speed) + '/s'
    return `${heading}<progress aria-label="下载进度" value="${p.downloaded}" max="${p.total}"></progress>
      <p>${percent}%　${byteSize(p.downloaded)} / ${byteSize(p.total)}　${speed}</p>
      ${p.retries ? `<small>网络中断或分段不可用，已重试 ${p.retries} 次</small>` : ''}`
  }
  return `${heading}<progress aria-label="${title}"></progress>
    <p>${phase === 'cancelled' ? '正在等待网络请求结束，当前版本会保留。' : '安装完成后会自动重启，请勿关闭启动器。'}</p>`
}

function updates(view: View) {
  const { checking, info, error, pending } = view.update
  const available = info && newer(info.latest, info.current)
  const history = info?.versions.filter(tag => newer(info.current, tag)) ?? []
  const compiling = !!view.status.precompile?.active
  const locked = sessionLocked(view.status) || !!checking
  const wait = compiling ? '，预编译结束后自动安装' : view.status.running ? '，游戏退出后自动安装' : ''
  const detail = checking ? '正在检查更新…' : error || (available
    ? `发现新版本 ${info.latest}${pending ? wait : ''}`
    : info ? '暂无新版本' : '')
  return `<div class="heading"><h2>Dayline ${e(info?.current ?? 'v' + version)}</h2>
      ${button('check-update', '检查更新', 'refresh', compiling || !!checking)}</div>
    <div class="rows">
      <div class="row"><div class="info"><strong>腾讯云 COS 优先</strong>
        <p class="${error ? 'error' : ''}" role="status">${e(detail)}</p></div>
        ${available ? button('install-update', '更新并重启', 'snapshot', locked, 'primary') : ''}</div>
      ${toggle('automatic', '自动更新', view.boot.automatic, compiling, '启动时自动安装新版本，完成后重启 Dayline。游戏或预编译结束后才会安装。')}
    </div>
    ${info ? `<div class="heading"><h2>历史版本</h2></div>
      <div class="rows">${history.map(tag => `<div class="row"><strong>${e(tag)}</strong>
        <button data-action="rollback" value="${e(tag)}" aria-label="回滚到 ${e(tag)}" ${locked ? 'disabled' : ''}>回滚</button></div>`).join('')
        || '<p class="hint">暂无可回滚的版本</p>'}</div>` : ''}`
}

function saveChoiceRow(choice: SaveChoice, locked: boolean) {
  const modified = choice.modified > 0
    ? new Date(choice.modified * 1000).toLocaleString('zh-CN', { dateStyle: 'medium', timeStyle: 'short' })
    : '未知'
  return `<div class="row"><div class="info"><strong>${e(choice.name)}</strong>
      <small>最近修改 ${e(modified)} · ${byteSize(choice.bytes)}</small>
      <p class="path">${e(choice.path)}</p></div>
    <div class="actions">
      <button data-action="open-save-source" value="${e(choice.id)}" aria-label="查看 ${e(choice.name)} 的原存档目录"${locked ? ' disabled' : ''}>查看目录</button>
      <button data-action="choose-saves" value="${e(choice.id)}" aria-label="选用 ${e(choice.name)} 的进度"${locked ? ' disabled' : ''}>选用此进度</button>
    </div></div>`
}

function saves(view: View) {
  const { dataDir, sharedSaves, hasSaves, saveChoices, previousSaves, saveError, migratedFrom } = view.boot
  const locked = sessionLocked(view.status)
  const choosing = needsSaveChoice(view.boot)
  const core = currentCore(view)
  const title = sharedSaves ? '内置核心 · 共享存档' : `${core?.name} · 独立存档`
  const detail = sharedSaves ? 'VODKA、LARP 和 Kovak 共用一份游戏进度。'
    : core?.prebuilt && !core.id.startsWith('local-') ? `${core.name} 使用独立存档，可在下方导入或备份进度。`
    : '本地核心的游戏进度与内置核心分开保存。'
  const hint = saveError ? '请解决下方问题后重试。'
    : choosing ? '请选择一份进度复制为共享存档，所有原存档都会保留。'
    : migratedFrom ? `已复制 ${migratedFrom} 的进度，原存档已保留。`
    : hasSaves ? '已有进度，为防止覆盖，已停用导入。' : locked ? '' : '还没有存档，可直接开始游戏或导入旧进度。'
  const canImport = !saveError && !choosing && !hasSaves
  return `<div class="heading"><h2>${e(title)}</h2>${button('saves', '导入本地存档', 'folder', locked || !canImport)}</div>
    <p class="hint">${detail}${e(hint)}</p>
    <div class="rows">
      ${saveError ? `<div class="row"><div class="info error path" role="alert">${e(saveError)}</div>
        ${button('retry-saves', '重新读取', 'refresh', locked)}</div>` : ''}
      ${choosing ? saveChoices.map(choice => saveChoiceRow(choice, locked)).join('') : ''}
      ${canImport ? (previousSaves ?? []).map((path, i) => `<div class="row"><div class="info"><strong>旧版存档</strong><p class="path">${e(path)}</p></div>
        <button data-action="previous-saves" value="${i}"${locked ? ' disabled' : ''}>${sharedSaves ? '导入为共享存档' : '导入到当前核心'}</button></div>`).join('') : ''}
      ${folder('data', sharedSaves ? '共享存档目录' : '存档与设置目录', dataDir)}
      <div class="row"><div class="info"><strong>手动备份</strong><p>备份完成后打开备份文件夹。</p></div>
        ${button('backup', '立即备份', 'snapshot', locked || !hasSaves || !!saveError)}</div>
      ${folder(sharedSaves ? 'history' : 'backups', '历史备份', '')}</div>`
}

function content(view: View) {
  switch (view.tab) {
    case 'home': return home(view)
    case 'updates': return updates(view)
    case 'settings':
    case 'keyboard': return settings(view)
    case 'mods': return mods(view)
    case 'saves': return saves(view)
    case 'logs': return `<div class="heading"><h2>控制台</h2>
      <div class="actions">${button('copy', '复制日志', 'copy')}${button('open-logs', '打开文件夹', 'folder')}</div></div>
      <pre id="logs" tabindex="0">${e(logsText(view.status))}</pre>`
  }
}

export function render(view: View) {
  const { config, cores } = view.boot
  const core = currentCore(view)
  const running = view.status.running
  const locked = sessionLocked(view.status)
  const compiling = !!view.status.precompile?.active
  const checkSaves = !running && (!!view.boot.saveError || needsSaveChoice(view.boot))
  const light = config.theme === 'light'
  const shortcuts = view.pad ? 'LB / RB 切页　A 确认　B 返回' : 'Ctrl 1 – 7 切换页面'
  const installing = view.update.installing
  const inert = installing ? 'inert' : ''
  return `<aside ${inert}>
    <div class="brand" data-tauri-drag-region="deep" role="img" aria-label="Dayline">${sunrise}<b>DAYLINE</b></div>
    <nav aria-label="主导航">${tabs.map(([id, title]) => id === 'updates' ? '' : `<button data-tab="${id}" title="${title}" aria-current="${view.tab === id ? 'page' : 'false'}">${icon(id)}<span>${title}</span></button>`).join('')}</nav>
    <div class="foot">${updateLink(view)}${button('theme', light ? '深色模式' : '浅色模式', light ? 'moon' : 'sun', locked, 'plain')}
    <small>${shortcuts}</small></div>
  </aside>
  <main ${inert}>
    <header data-tauri-drag-region="deep"><h1>${tabs.find(([id]) => id === view.tab)?.[1]}</h1>${profile(view)}</header>
    ${compiling && view.tab !== 'home' ? '<div class="notice">正在预编译，可在「启动游戏」查看进度或取消。</div>'
      : running && view.tab === 'updates' ? '<div class="notice">退出游戏后才能安装或回滚版本。</div>'
      : running && view.tab !== 'home' ? `<div class="notice">${core?.base === 'darner' ? '游戏运行中，可在游戏内按 F1 / F10 打开 Darner 原生菜单。' : '游戏运行中，按 F9 查看性能，按 F10 调整设置。'}</div>` : ''}
    <section id="page">${content(view)}</section>
    <footer>
      <div class="engine"><small>游戏核心</small><div class="segments cores" role="group" aria-label="游戏核心">
        ${cores.map(c => `<button data-core="${e(c.id)}" title="${e(c.name + ' ' + c.version)}" aria-pressed="${c.id === config.core}"
          ${locked || !c.available ? 'disabled' : ''}>${e(c.name)}${c.available ? '' : ' · 未安装'}</button>`).join('')}
      </div>${button('import', '添加本地核心', 'plus', locked, 'square plain')}</div>
      <div class="launch"><small title="${e(core?.name + ' ' + core?.version)}">${core?.id.startsWith('local-') ? '本地核心 · 自带菜单' : running ? '运行中' : core?.prebuilt ? `原生菜单 · ${e(core.version)}` : e(core?.version)}</small>
      ${checkSaves && view.tab !== 'saves' ? button('select-progress', view.boot.saveError ? '检查存档' : '选择共享存档', 'saves', compiling, 'primary')
        : button(running ? 'stop' : 'play', running ? '停止游戏' : '开始游戏', running ? 'stop' : 'play',
          compiling || checkSaves || (!running && !core?.available), running ? 'stop' : 'primary')}</div>
    </footer>
  </main>
  ${installing ? `<div class="installing"><div class="transfer" role="status">${transferStatus(view.update)}</div>
    ${view.update.progress?.phase === 'checking' || view.update.progress?.phase === 'downloading'
      ? '<button data-action="cancel-update">取消更新</button>' : ''}</div>` : ''}
  <div id="message" role="status" hidden></div>`
}
