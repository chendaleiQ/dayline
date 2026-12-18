import { escapeHtml as e, icon, type Icon } from './icons'
import { matches, requiresTrainer, splitKeys, supported, trainers, valuesOf, type Bootstrap, type Setting, type Status } from './model'

export const tabs = [
  ['home', '启动游戏'], ['settings', '游戏设置'], ['keyboard', '按键绑定'],
  ['mods', '模组管理'], ['saves', '存档管理'], ['logs', '运行日志'],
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
}

function button(action: string, label: string, glyph?: Icon, disabled = false, cls = '') {
  return `<button type="button" data-action="${action}" class="${cls}" ${disabled ? 'disabled' : ''} title="${e(label)}">
    ${glyph ? icon(glyph) : ''}<span>${e(label)}</span></button>`
}

function select(name: string, label: string, current: string, options: {value: string; label: string; disabled?: boolean}[], disabled: boolean) {
  return `<label class="select"><select data-select="${e(name)}" aria-label="${e(label)}" ${disabled ? 'disabled' : ''}>
    ${options.map(o => `<option value="${e(o.value)}" ${o.disabled ? 'disabled' : ''} ${o.value === current ? 'selected' : ''}>${e(o.label)}${o.disabled ? ' · 不支持' : ''}</option>`).join('')}
  </select>${icon('down')}</label>`
}

function profile(view: View) {
  const { config } = view.boot
  const names = Object.keys(config.profiles).map(value => ({ value, label: value }))
  return `<div class="profile"><small>设置方案</small>
    ${select('profile', '设置方案', config.profile, names, view.status.running)}
    ${button('profiles', '管理方案', 'edit', view.status.running, 'square')}</div>`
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

function home(view: View) {
  const { config } = view.boot
  const running = view.status.running
  const ids = ['console', 'resolution', 'upscaler', 'upscaler_mode', 'frame_generation', 'frame_generator', 'frame_rate']
  const quick = ids.map(id => view.catalog.find(d => d.id === id)).filter((d): d is Setting => !!d)
  const title = running ? '游戏运行中' : view.invalidPath ? '检查游戏目录' : !config.gameDir ? '选择游戏目录'
    : !currentCore(view)?.available ? '请选择已安装的核心' : '准备就绪'
  const detail = running ? '游戏内按 F10 调整设置' : view.invalidPath || config.gameDir || '选择包含 game_scarlett_master.exe 的文件夹'
  return `<div class="hero">${contour()}
    <div class="hero-text"><h2>${title}</h2><p title="${e(detail)}">${icon('folder')}<bdi>${e(detail)}</bdi></p></div>
    ${button('game', config.gameDir ? '更改目录' : '选择目录', 'folder', running)}
  </div>
  <div class="heading"><h2>快捷设置</h2>${button('all', '全部设置', 'right', false, 'link next')}</div>
  <div class="rows quick">${quick.map(d => settingRow(view, d, true)).join('')}
    ${toggle('skipIntro', '跳过开场动画', config.skipIntro, running)}
  </div>`
}

function toggle(field: string, label: string, checked: boolean, disabled: boolean) {
  return `<div class="row"><strong>${e(label)}</strong><button class="toggle" role="switch" aria-label="${e(label)}"
    data-action="${e(field)}" aria-checked="${checked}" ${disabled ? 'disabled' : ''}></button></div>`
}

function keyButtons(def: Setting, value: string, single: boolean, locked: boolean) {
  const keys = splitKeys(value)
  return `<div class="keys">${keys.map((token, index) =>
    `<span class="key"><button data-bind="${e(def.id)}" data-index="${index}" aria-label="${e(def.label + ' · ' + token)}" ${locked ? 'disabled' : ''}>${e(token)}</button>
     <button data-unbind="${e(def.id)}" data-index="${index}" title="移除 ${e(token)}" ${locked ? 'disabled' : ''}>${icon('close')}</button></span>`).join('')}
    <button data-bind="${e(def.id)}" data-index="${keys.length}" class="add-key" ${locked || (keys.length && single) ? 'disabled' : ''}
      ${keys.length && single ? 'title="当前核心仅支持单键"' : ''}>${icon('plus')}${keys.length ? '添加' : '绑定'}</button>
  </div>`
}

function settingRow(view: View, def: Setting, quick = false) {
  const { config } = view.boot
  const value = valuesOf(config)[def.id] ?? def.default
  const base = currentCore(view)?.base ?? 'vodka'
  const mapping = def[base]
  const disabled = view.status.running || !mapping
  const warning = !mapping ? '当前核心不支持' : mapping.single && value.includes(',') ? '当前核心只使用第一个键，其他按键已保留' : !supported(def, base, value) ? '此值不支持，已保留' : ''
  const options = def.choices.map(o => ({ ...o, disabled: !supported(def, base, o.value) }))
  if (def.kind === 'choice' && !options.some(o => o.value === value)) options.unshift({ value, label: value, disabled: true })
  const segmented = (options.length <= 4 && options.every(o => o.label.length <= 9)) ||
    ['frame_rate', 'frame_generation', 'upscaler', 'frame_generator'].includes(def.id)
  const description = def.kind === 'key' && def.description === '设置“' + def.label + '”的键盘或鼠标按键。'
    ? '默认按键 · ' + (def.default || '未绑定') : def.description
  const control = def.kind === 'key' ? keyButtons(def, value, !!mapping?.single, disabled)
    : segmented && options.length
    ? `<div class="segments" role="group" aria-label="${e(def.label)}">${options.map(o => `<button data-choice="${e(def.id)}" value="${e(o.value)}"
          aria-pressed="${o.value === value}" ${disabled || o.disabled ? 'disabled' : ''} title="${e(o.label)}${o.disabled ? ' · 当前核心不支持' : ''}">${e(def.id === 'frame_rate' && o.value === 'unlimited' ? '不限' : o.label.replace(/ FPS$/, '').replace(/^(\d+)x$/, '$1×'))}</button>`).join('')}</div>`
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
    return matches(d, view.query) || (inKeys && (values[d.id] ?? d.default).toLowerCase().includes(view.query.toLowerCase()))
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
    ${button('reset', '恢复默认', 'back', view.status.running || !rows.length)}
  </div>
  ${keys ? '<p class="hint">点击按键重新绑定，支持键盘和鼠标侧键。按 Esc 取消录入。</p>' :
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
  const locked = view.status.running
  const isBogdy = currentCore(view)?.base === 'bogdy'
  function group(label: string, hint: string, entries: Bootstrap['plugins']) {
    if (!entries.length) return ''
    return `<div class="heading"><h2>${label}</h2><small>${hint}</small></div>
      <div class="rows">${entries.map(plugin => {
        const { id, name } = plugin
        const selected = config.plugins[id] ?? plugin.enabled
        const ownerId = requiresTrainer.get(id)
        const owner = plugins.find(p => p.id === ownerId)
        const reason = id === 'bogdymenu' && !isBogdy ? '仅支持 Bogdy 核心'
          : !plugin.compatible ? '当前核心不支持'
          : ownerId && !owner?.compatible ? '所需修改器不可用' : ''
        const warning = reason && (reason + (selected ? '，已保留选择，当前不加载' : ''))
        return `<div class="row"><div class="info"><strong>${e(name)}</strong> <small>${e(plugin.version)}</small>
          ${owner ? `<small class="requires">依赖 ${e(owner.name)}</small>` : ''}
          ${warning ? `<small class="warning">${warning}</small>` : ''}
          <p>${e(plugin.description)}</p></div>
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
    ${group('修改器', '最多启用一个，也可全部关闭', plugins.filter(p => trainers.has(p.id)))}
    ${group('扩展插件', '启用时自动切换修改器，关闭修改器会停用对应扩展', plugins.filter(p => requiresTrainer.has(p.id)))}
    ${group('其他插件', '下次启动生效', plugins.filter(p => !trainers.has(p.id) && !requiresTrainer.has(p.id)))}
    ${!plugins.length ? '<p class="empty">暂无插件，可从本地目录导入。</p>' : ''}
  </div>`
}

function content(view: View) {
  const { dataDir } = view.boot
  switch (view.tab) {
    case 'home': return home(view)
    case 'settings':
    case 'keyboard': return settings(view)
    case 'mods': return mods(view)
    case 'saves': return `<div class="heading"><h2>${e(currentCore(view)?.name)} · 本地数据</h2>${button('saves', '导入本地存档', 'folder', view.status.running)}</div><div class="rows">
      ${folder('data', '存档与设置目录', dataDir)}
      <div class="row"><div class="info"><strong>手动备份</strong><p>备份完成后打开备份文件夹。</p></div>
        ${button('backup', '立即备份', 'snapshot', view.status.running)}</div>
      ${folder('backups', '历史备份', '')}</div>`
    case 'logs': return `<div class="heading"><h2>控制台</h2>
      <div class="actions">${button('copy', '复制日志', 'copy')}${button('open-logs', '打开文件夹', 'folder')}</div></div>
      <pre id="logs" tabindex="0">${e(logsText(view.status))}</pre>`
  }
}

export function render(view: View) {
  const { config, cores } = view.boot
  const core = currentCore(view)
  const running = view.status.running
  const light = config.theme === 'light'
  const shortcuts = view.pad ? 'LB / RB 切页　A 确认　B 返回' : 'Ctrl 1 – 6 切换页面'
  return `<aside>
    <div class="brand"><svg viewBox="0 0 40 32" aria-hidden="true"><path d="M0 3h10l7 14L28 3h11L16 31Z" fill="currentColor"/><path d="M14 3h9l-5.5 7Z" fill="currentColor"/></svg><b>VODKA</b></div>
    <nav aria-label="主导航">${tabs.map(([id, title]) => `<button data-tab="${id}" title="${title}" aria-current="${view.tab === id ? 'page' : 'false'}">${icon(id)}<span>${title}</span></button>`).join('')}</nav>
    <div class="foot">${button('theme', light ? '深色模式' : '浅色模式', light ? 'moon' : 'sun', running, 'plain')}
    <small>${shortcuts}</small></div>
  </aside>
  <main>
    <header><h1>${tabs.find(([id]) => id === view.tab)?.[1]}</h1>${profile(view)}</header>
    ${running && view.tab !== 'home' ? '<div class="notice">游戏运行中，按 F10 调整游戏内设置。</div>' : ''}
    <section id="page">${content(view)}</section>
    <footer>
      <div class="engine"><small>游戏核心</small><div class="segments cores" role="group" aria-label="游戏核心">
        ${cores.map(c => `<button data-core="${e(c.id)}" title="${e(c.name + ' ' + c.version)}" aria-pressed="${c.id === config.core}"
          ${running || !c.available ? 'disabled' : ''}>${e(c.name)}${c.available ? '' : ' · 未安装'}</button>`).join('')}
      </div>${button('import', '添加本地核心', 'plus', running, 'square plain')}</div>
      <div class="launch"><small title="${e(core?.name + ' ' + core?.version)}">${core?.base === 'bogdy' ? '仅支持 AMD · 原生 F10' : core?.id.startsWith('local-') ? '本地核心 · 自带菜单' : running ? '运行中' : e(core?.version)}</small>
      ${button(running ? 'stop' : 'play', running ? '停止游戏' : '开始游戏', running ? 'stop' : 'play',
        !running && !core?.available, running ? 'stop' : 'primary')}</div>
    </footer>
  </main>
  <div id="message" role="status" hidden></div>`
}
