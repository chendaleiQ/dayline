import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createServer } from 'vite'

const server = await createServer({
  configFile: false, server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => server.close())
const { keycap, keyLabel, mouseKeys } = await server.ssrLoadModule('/src/keycaps.ts')
const { keyName, replaceBinding } = await server.ssrLoadModule('/src/model.ts')
const { render, visibleRows } = await server.ssrLoadModule('/src/view.ts')
const catalog = JSON.parse(readFileSync(new URL('../catalog.json', import.meta.url)))

test('五种鼠标键按浏览器按钮编号录入，图形分别高亮一个按键', () => {
  const icons = new Set()
  const byButton = ['Mouse1', 'Mouse3', 'Mouse2', 'Mouse4', 'Mouse5']
  for (const [index, label] of ['左键', '右键', '中键', '侧键 4', '侧键 5'].entries()) {
    const token = 'Mouse' + (index + 1)
    assert.equal(byButton[mouseKeys.find(item => item.token === token).button], token)
    assert.equal(keyLabel(token), '鼠标' + label)
    const html = keycap(token)
    assert.ok(html.includes(label))
    const svg = html.match(/<svg[^>]+aria-hidden="true"[^>]*>[\s\S]*?<\/svg>/)[0]
    assert.equal(svg.split('fill="var(--accent)"').length, 2)
    icons.add(svg)
  }
  assert.equal(icons.size, 5)
})

test('方向键、虚拟键码和组合键可读，未知按键按原文安全显示', () => {
  for (const [code, text] of Object.entries({
    ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓',
    Numpad3: '小键盘 3', NumpadAdd: '小键盘 +', Delete: 'Delete', Space: '空格',
    ShiftLeft: 'Shift', ControlRight: 'Ctrl', Comma: ',',
  })) assert.ok(keycap(keyName(code, '')).includes('>' + text + '<'), code)
  assert.equal(keyLabel('0xa3'), '右 Ctrl')
  assert.equal(keyLabel('0x01'), '鼠标左键')
  assert.equal(keyLabel('Ctrl+Mouse2'), 'Ctrl + 鼠标右键')
  assert.match(keycap('Ctrl+Mouse2'), /Ctrl[\s\S]*<svg[\s\S]*右键/)
  assert.ok(keycap('0xFF').includes('0xFF'))
  assert.ok(keycap('<unknown>').includes('&lt;unknown&gt;'))
})

test('单键核心只改首键，保留其他绑定，逐个移除或去重后下一键生效', () => {
  const keys = 'Mouse4, Mouse5, P'
  assert.equal(replaceBinding('', 0, 'Mouse1', true), 'Mouse1')
  assert.equal(replaceBinding(keys, 0, 'Mouse4', true), keys)
  assert.equal(replaceBinding(keys, 0, 'Mouse1', true), 'Mouse1, Mouse5, P')
  assert.equal(replaceBinding(keys, 0, 'Mouse5', true), 'Mouse5, P')
  assert.equal(replaceBinding('Q,mouse5,0x06,P', 0, 'Mouse5', true), 'Mouse5,P')
  assert.equal(replaceBinding(keys, 1, 'R', true), keys)
  assert.equal(replaceBinding(keys, 3, 'R', true), keys)
  assert.equal(replaceBinding(keys, 0, '', true), 'Mouse5, P')
  assert.equal(replaceBinding(keys, 1, '', true), 'Mouse4, P')
  assert.equal(replaceBinding('P', 0, '', true), '')
  assert.equal(replaceBinding(keys, 3, 'Mouse5', false), keys)
  assert.equal(replaceBinding(keys, 3, 'R', false), 'Mouse4, Mouse5, P, R')
})

test('按当前键名或代码搜索，切换单键核心与运行状态保持键值和编辑索引', () => {
  const id = 'control.shoot_key'
  const profiles = { 默认: { [id]: 'Mouse4, 0x63' } }
  const cores = ['vodka', 'larp'].map(base => ({ id: base, base, available: true }))
  const config = { core: 'vodka', profile: '默认', profiles }
  const view = { tab: 'keyboard', catalog, boot: { config, cores }, status: {}, update: {} }
  for (const query of ['射击 鼠标侧键 4', '射击 侧键4', '射击 Mouse4', '小键盘3', '0x63']) {
    assert.deepEqual(visibleRows({ ...view, query }).map(d => d.id), [id])
  }
  assert.ok(!visibleRows({ ...view, query: '左键' }).some(d => d.id === id))
  view.query = '射击 侧键4'
  assert.match(render(view), /默认按键 · 鼠标左键/)
  config.core = 'larp'
  const html = render(view)
  assert.match(html, /当前核心只使用第一个键，移除后下一键生效/)
  assert.match(html, /data-index="0" title="移除 鼠标侧键 4，下一键将生效"/)
  assert.match(html, /data-index="1"[^>]*当前核心不使用此键" disabled/)
  assert.doesNotMatch(html, /data-index="0"[^>]*disabled|data-unbind="[^"]+"[^>]*disabled/)
  assert.match(html, /data-index="2" class="add-key"[^>]*disabled/)
  view.status.running = true
  const locked = render(view)
  for (const kind of ['bind', 'unbind']) {
    for (const i of [0, 1]) assert.ok(locked.includes('data-' + kind + '="' + id + '" data-index="' + i + '"'))
  }
  assert.doesNotMatch(locked, /<button data-(?:un)?bind="[^"]+"(?![^>]*disabled)/)
  assert.equal(profiles.默认[id], 'Mouse4, 0x63')
})
