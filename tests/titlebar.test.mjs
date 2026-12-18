import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { setImmediate } from 'node:timers/promises'
import { createServer } from 'vite'

const server = await createServer({
  configFile: false, server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => server.close())
const { mountTitlebar } = await server.ssrLoadModule('/src/titlebar.ts')

test('主窗口使用自绘标题栏，允许拖拽、最小化、最大化和正常关闭', () => {
  const read = file => readFileSync(new URL('../' + file, import.meta.url), 'utf8')
  const main = JSON.parse(read('src-tauri/tauri.conf.json')).app.windows.find(w => w.label === 'main')
  assert.equal(main.decorations, false)
  assert.equal(main.shadow, false) // The Windows shadow adds a 1 px white border.
  const { windows, permissions } = JSON.parse(read('src-tauri/capabilities/main.json'))
  assert.deepEqual(windows, ['main'])
  assert.ok(permissions.includes('core:default'))
  for (const name of ['start-dragging', 'minimize', 'toggle-maximize', 'close']) {
    assert.ok(permissions.includes('core:window:allow-' + name))
  }
  assert.ok(!permissions.includes('core:window:allow-destroy'))
  assert.match(read('index.html'), /id="titlebar"[^>]+data-tauri-drag-region/)
})

test('窗口按钮走原生操作，系统调整窗口后同步图标和辅助名称，忽略过期状态', async () => {
  const buttons = []
  const bar = {
    ownerDocument: {
      createElement(tag) {
        assert.equal(tag, 'button')
        return { setAttribute(key, value) { this[key] = value } }
      },
    },
    append(button) { buttons.push(button) },
  }
  const actions = []
  let resized
  const win = {
    async minimize() { actions.push('minimize') },
    async toggleMaximize() { actions.push('toggleMaximize') },
    async close() { actions.push('close') },
    async isMaximized() { return false },
    async onResized(callback) { resized = callback },
  }
  mountTitlebar(bar, win, assert.fail)
  await setImmediate()
  assert.deepEqual(buttons.map(b => b['aria-label']), ['最小化', '最大化', '关闭窗口'])
  const maximize = buttons[1]
  const original = maximize.innerHTML
  for (const button of buttons) await button.onclick()
  assert.deepEqual(actions, ['minimize', 'toggleMaximize', 'close'])

  const stale = Promise.withResolvers()
  win.isMaximized = () => stale.promise
  resized()
  win.isMaximized = async () => true
  resized()
  stale.resolve(false)
  await setImmediate()
  assert.equal(maximize['aria-label'], '还原')
  assert.equal(maximize.title, '还原')
  assert.notEqual(maximize.innerHTML, original)
  win.isMaximized = async () => false
  resized()
  await setImmediate()
  assert.equal(maximize['aria-label'], '最大化')
  assert.equal(maximize.innerHTML, original)
})
