export type Values = Record<string, string>
export type Base = 'vodka' | 'larp' | 'kovak' | 'bogdy'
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
  bogdy?: Mapping
}
export interface Config {
  core: string
  gameDir: string
  theme: 'dark' | 'light'
  profile: string
  profiles: Record<string, Values>
  plugins: Record<string, boolean>
  mods: boolean
  skipIntro: boolean
}
export interface Core {
  id: string
  name: string
  version: string
  available: boolean
  base: Base
}
export interface Bootstrap {
  automatic: boolean
  config: Config
  cores: Core[]
  dataDir: string
  modsDir: string
  plugins: {id: string; name: string; description: string; version: string; compatible: boolean; enabled: boolean}[]
}
export interface Status {
  running: boolean
  logs: string[]
  revision: number
}

export interface UpdateInfo {
  current: string
  latest: string
  versions: string[]
  automatic: boolean
}
export interface UpdateState {
  info?: UpdateInfo
  checking?: boolean
  pending?: boolean
  installing?: string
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

export function autoUpdateTarget(state: UpdateState, automatic: boolean, running: boolean) {
  const { info, pending, checking, installing } = state
  if (!pending || !automatic || running || checking || installing || !info?.automatic) return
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

export const trainers = new Set(['kerosene', 'vicemenu', 'bogdymenu'])
export const requiresTrainer = new Map([['chaos', 'kerosene'], ['garage', 'vicemenu']])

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

export function matches(def: Setting, query: string) {
  const content = [def.id, def.label, def.group, def.description, ...def.choices.map(o => o.label)].join(' ').toLowerCase()
  return query.trim().toLowerCase().split(/\s+/).every(word => content.includes(word))
}

const named: Values = {
  Space: 'Space', Enter: 'Enter', Tab: 'Tab', Backspace: 'Backspace', CapsLock: 'CapsLock',
  ShiftLeft: 'Shift', ShiftRight: 'Shift', ControlLeft: 'Ctrl', ControlRight: 'Ctrl',
  AltLeft: 'Alt', AltRight: 'Alt', ArrowLeft: 'Left', ArrowRight: 'Right', ArrowUp: 'Up', ArrowDown: 'Down',
  NumpadEnter: 'Enter', NumpadMultiply: '0x6A', NumpadAdd: '0x6B', NumpadSubtract: '0x6D',
  NumpadDecimal: '0x6E', NumpadDivide: '0x6F', PageUp: '0x21', PageDown: '0x22', Insert: '0x2D',
  Home: '0x24', End: '0x23', Semicolon: '0xBA', Equal: '0xBB', Comma: '0xBC', Minus: '0xBD',
  Period: '0xBE', Slash: '0xBF', Backquote: '0xC0', BracketLeft: '0xDB', Backslash: '0xDC',
  BracketRight: '0xDD', Quote: '0xDE',
}
export function keyName(code: string, key: string) {
  if (code === 'F10') return undefined
  if (/^Numpad\d$/.test(code)) return '0x6' + code.slice(-1)
  if (/^Digit\d$/.test(code)) return code.slice(-1)
  if (/^[a-z0-9]$/i.test(key)) return key.toUpperCase()
  if (/^Key[A-Z]$/.test(code)) return code.slice(-1)
  if (/^F([1-9]|1[012])$/.test(code)) return code
  return named[code]
}

export function splitKeys(value: string) {
  return value.split(',').map(k => k.trim()).filter(Boolean)
}

export function replaceBinding(value: string, index: number, token: string, single: boolean) {
  if (single && token) return token
  const keys = splitKeys(value)
  if (token) keys[index] = token
  else keys.splice(index, 1)
  return [...new Set(keys)].join(',')
}
