export type Values = Record<string, string>
export type Base = 'vodka' | 'larp' | 'kovak' | 'darner'
export interface Mapping {
  file: string
  key: string
  values?: Values
  single?: boolean
}
export interface Setting {
  id: string
  label: string
  description: string
  group: string
  kind: 'choice' | 'key'
  choices: {value: string; label: string}[]
  default: string
  vodka?: Mapping
  larp?: Mapping
  kovak?: Mapping
  darner?: Mapping
}
export interface Config {
  core: string
  gameDir: string
  theme: 'dark' | 'light'
  profile: string
  profiles: Record<string, Values>
  plugins: Record<string, boolean>
  trainerKeys?: Record<string, string>
  garageKey?: string
  mods: boolean
  skipIntro: boolean
}
export interface Core {
  id: string
  name: string
  version: string
  available: boolean
  base: Base
  prebuilt?: boolean
}
export interface SaveChoice {
  id: string
  name: string
  modified: number
  bytes: number
  path: string
}
export interface Bootstrap {
  automatic: boolean
  config: Config
  cores: Core[]
  dataDir: string
  sharedSaves: boolean
  saveChoices: SaveChoice[]
  hasSaves: boolean
  migratedFrom?: string | null
  saveError?: string | null
  previousSaves?: string[]
  modsDir: string
  plugins: {id: string; name: string; description: string; version: string; compatible: boolean; enabled: boolean}[]
}
export function needsSaveChoice(boot: Bootstrap) {
  return boot.sharedSaves && !boot.hasSaves && !boot.saveError && boot.saveChoices.length > 0
}

export interface Precompile {
  active: boolean
  stopping: boolean
  current: number
  total: number
  core: string
  stage: string
  done: number
  count: number
  elapsed: number
  results: string[]
}
export interface Status {
  running: boolean
  logs: string[]
  revision: number
  precompile?: Precompile | null
}

export function sessionLocked(status: Status) {
  return status.running || !!status.precompile?.active
}

export interface UpdateInfo {
  current: string
  latest: string
  versions: string[]
  automatic: boolean
}
export interface UpdateProgress {
  phase: 'checking' | 'downloading' | 'verifying' | 'preparing' | 'cancelled'
  downloaded: number
  total: number
  retries: number
  speed?: number
}
export interface UpdateState {
  info?: UpdateInfo
  checking?: boolean
  pending?: boolean
  installing?: string
  progress?: UpdateProgress
  error?: string
}

export function newer(tag: string, base: string) {
  const version = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/
  const a = version.exec(tag)?.slice(1).map(Number)
  const b = version.exec(base)?.slice(1).map(Number)
  if (!a || !b || Math.max(...a, ...b) > 65535) return false
  for (let i = 0; i < 3; i++) {
    if (a[i] !== b[i]) return a[i] > b[i]
  }
  return false
}

export function autoUpdateTarget(state: UpdateState, automatic: boolean, locked: boolean) {
  const { info, pending, checking, installing } = state
  if (!pending || !automatic || locked || checking || installing || !info?.automatic) return
  if (newer(info.latest, info.current)) return info.latest
}

// Selection and presentation are independent. Never remove a preference
// because it cannot be used by the current adapter.
export function supported(def: Setting, base: Base, value: string) {
  const binding = def[base]
  if (!binding) return false
  if (value === def.default) return true
  if (def.kind === 'key') return true
  return !binding.values || Object.hasOwn(binding.values, value)
}

export function valuesOf(config: Config) {
  return config.profiles[config.profile]
}

export function assignValue(config: Config, def: Setting, value: string) {
  const profile = valuesOf(config)
  if (value === def.default) delete profile[def.id]
  else profile[def.id] = value
}

export function canSwitchProfile(config: Config, name: string) {
  return name !== config.profile && Object.hasOwn(config.profiles, name)
}

export function editProfile(config: Config, action: 'copy' | 'rename' | 'delete', input: string) {
  const name = input.trim()
  const previous = config.profile
  if (action === 'delete') {
    const next = Object.keys(config.profiles).find(key => key !== previous)
    if (!next) throw Error('至少保留一个方案')
    config.profile = next
  } else {
    if (action === 'rename' && previous === name) return
    if (!name || name.length > 40 || /[\u0000-\u001f]/.test(name)) throw Error('请输入 1 至 40 个字符的方案名')
    if (Object.hasOwn(config.profiles, name) || Object.hasOwn(Object.prototype, name)) throw Error('换一个方案名再试')
    config.profiles[name] = { ...valuesOf(config) }
    config.profile = name
  }
  if (action !== 'copy') delete config.profiles[previous]
}

export const trainerMenuKeys: Record<string, string[]> = {
  kerosene: ['F4', 'PageUp', 'PageDown', 'End', 'Pause', 'ScrollLock'],
  vicemenu: ['F4', 'PageUp', 'PageDown', 'F1', 'F3', 'F12'],
}
export const trainers = new Set(Object.keys(trainerMenuKeys))
export const garageKeys = ['', 'F11', 'F12', 'NUMPAD0', 'HOME', 'END']
export const requiresTrainer = new Map([['chaos', 'kerosene'], ['garage', 'vicemenu']])

export function assignTrainerKey(config: Config, id: string, key: string) {
  if (!trainers.has(id) || !trainerMenuKeys[id].includes(key)) throw Error('此修改器不支持该菜单键')
  if (id === 'vicemenu' && key === config.garageKey) throw Error('该键已用于召唤收藏车')
  config.trainerKeys ??= {}
  config.trainerKeys[id] = key
}

export function assignGarageKey(config: Config, key: string) {
  if (!garageKeys.includes(key)) throw Error('不支持该召车键')
  if (key && key === config.trainerKeys?.vicemenu) throw Error('该键已用于打开 ViceMenu')
  config.garageKey = key
}

export function togglePlugin(config: Config, plugins: Bootstrap['plugins'], id: string) {
  const target = plugins.find(p => p.id === id)
  if (!target) throw Error('找不到此插件')
  const enable = !(config.plugins[id] ?? target.enabled)
  if (enable && !target.compatible) throw Error('此插件不支持当前核心')

  const required = requiresTrainer.get(id)
  if (enable && required && !plugins.some(p => p.id === required && p.compatible)) {
    throw Error('请先安装适用于当前核心的 ' + (required === 'kerosene' ? 'Kerosene' : 'ViceMenu'))
  }

  // Choosing an extension and its trainer is one change, saved together.
  const chosen = enable && (required ?? (trainers.has(id) ? id : undefined))
  if (chosen) {
    for (const plugin of plugins) {
      if (trainers.has(plugin.id)) config.plugins[plugin.id] = plugin.id === chosen
      const owner = requiresTrainer.get(plugin.id)
      if (owner && owner !== chosen) config.plugins[plugin.id] = false
    }
  } else if (!enable && trainers.has(id)) {
    for (const [extension, owner] of requiresTrainer) {
      if (owner === id && plugins.some(p => p.id === extension)) config.plugins[extension] = false
    }
  }
  config.plugins[id] = enable
}

export function matches(def: Setting, query: string, description = def.description) {
  const content = [def.id, def.label, def.group, description, ...def.choices.map(o => o.label)].join(' ').toLowerCase()
  return query.trim().toLowerCase().split(/\s+/).every(word => content.includes(word))
}

const named: Values = {
  Space: 'Space', Enter: 'Enter', Tab: 'Tab', Backspace: 'Backspace', CapsLock: 'CapsLock',
  ShiftLeft: 'Shift', ShiftRight: 'Shift', ControlLeft: 'Ctrl', ControlRight: 'Ctrl',
  AltLeft: 'Alt', AltRight: 'Alt', ArrowLeft: 'Left', ArrowRight: 'Right', ArrowUp: 'Up', ArrowDown: 'Down',
  NumpadEnter: 'Enter', NumpadMultiply: '0x6A', NumpadAdd: '0x6B', NumpadSubtract: '0x6D',
  NumpadDecimal: '0x6E', NumpadDivide: '0x6F', PageUp: '0x21', PageDown: '0x22', Insert: '0x2D', Delete: '0x2E',
  Home: '0x24', End: '0x23', Semicolon: '0xBA', Equal: '0xBB', Comma: '0xBC', Minus: '0xBD',
  Period: '0xBE', Slash: '0xBF', Backquote: '0xC0', BracketLeft: '0xDB', Backslash: '0xDC',
  BracketRight: '0xDD', Quote: '0xDE',
}
export function reservedHotkey(code: string) {
  return /^(F[5-9]|F10|BracketLeft|BracketRight)$/.test(code)
}
export function keyName(code: string, key: string) {
  if (reservedHotkey(code)) return undefined
  if (/^Numpad\d$/.test(code)) return '0x6' + code.slice(-1)
  if (/^Digit\d$/.test(code)) return code.slice(-1)
  if (/^[a-z0-9]$/i.test(key)) return key.toUpperCase()
  if (/^Key[A-Z]$/.test(code)) return code.slice(-1)
  if (/^F([1-9]|1[012])$/.test(code)) return code
  return named[code]
}

// Native menus can save Windows virtual-key codes. Use the name for display and comparison only.
const virtual: Record<number, string> = {
  1: 'Mouse1', 2: 'Mouse2', 4: 'Mouse3', 5: 'Mouse4', 6: 'Mouse5',
  8: 'Backspace', 9: 'Tab', 13: 'Enter', 16: 'Shift', 17: 'Ctrl', 18: 'Alt', 20: 'CapsLock',
  27: 'Esc', 32: 'Space', 33: 'Page Up', 34: 'Page Down', 35: 'End', 36: 'Home',
  37: 'Left', 38: 'Up', 39: 'Right', 40: 'Down', 45: 'Insert', 46: 'Delete',
  0x6A: '小键盘 *', 0x6B: '小键盘 +', 0x6D: '小键盘 -', 0x6E: '小键盘 .', 0x6F: '小键盘 /',
  0xA0: '左 Shift', 0xA1: '右 Shift', 0xA2: '左 Ctrl', 0xA3: '右 Ctrl', 0xA4: '左 Alt', 0xA5: '右 Alt',
  0xBA: ';', 0xBB: '=', 0xBC: ',', 0xBD: '-', 0xBE: '.', 0xBF: '/', 0xC0: '`',
  0xDB: '[', 0xDC: '\\', 0xDD: ']', 0xDE: "'",
}

export function decodeKey(token: string) {
  if (!/^0x[0-9a-f]{2}$/i.test(token)) return token
  const vk = Number(token)
  if (vk >= 0x60 && vk <= 0x69) return '小键盘 ' + (vk - 0x60)
  if (vk >= 0x70 && vk <= 0x87) return 'F' + (vk - 0x6F)
  if ((vk >= 48 && vk <= 57) || (vk >= 65 && vk <= 90)) return String.fromCharCode(vk)
  return virtual[vk] ?? token
}

export function splitKeys(value: string) {
  return value.split(',').map(k => k.trim()).filter(Boolean)
}

export function replaceBinding(value: string, index: number, token: string, single: boolean) {
  const keys = splitKeys(value)
  // A single-key core can only bind slot zero. Removing a visible key still
  // targets its own slot, so removing the first promotes the next one.
  if (index < 0 || index > keys.length || (single && token && index !== 0)) return value
  if (token) keys[index] = token
  else keys.splice(index, 1)
  const seen = new Set<string>()
  const unique = keys.filter(key => {
    const id = decodeKey(key).toLowerCase()
    if (seen.has(id)) return false
    seen.add(id)
    return true
  })
  return unique.join(value.includes(', ') ? ', ' : ',')
}
