import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const rows = JSON.parse(readFileSync(new URL('../catalog.json', import.meta.url)))
const index = Object.fromEntries(rows.map(row => [row.id, row]))
const cores = ['vodka', 'larp', 'kovak', 'bogdy']

test('每个设置和键位在一个核心中只写入一次，且没有空选项', () => {
  assert.equal(Object.keys(index).length, rows.length)
  assert.equal(new Set(rows.map(row => row.label)).size, rows.length)
  const targets = new Set()
  for (const row of rows) {
    const values = row.choices.map(c => c.value)
    assert.ok(row.label && row.description && row.group, row.id)
    assert.ok(cores.some(core => row[core]), row.id)
    assert.ok(row.choices.every(c => c.label && cores.some(core => row[core]?.values?.[c.value])), row.id)
    assert.equal(values.length, new Set(values).size, row.id)
    for (const core of cores) {
      const native = row[core]
      if (!native) continue
      const dest = [core, native.file, native.key.toLowerCase()].join('/')
      assert.ok(!targets.has(dest), dest)
      targets.add(dest)
      if (row.kind === 'key') {
        assert.equal(native.file, 'controls')
        assert.equal(typeof native.single, 'boolean')
        assert.equal(values.length, 0)
      } else {
        assert.equal(row.default, 'default')
        assert.equal(native.values.default, 'default')
        assert.ok(Object.keys(native.values).length > 1, dest)
        assert.ok(Object.keys(native.values).every(v => values.includes(v)), dest)
        assert.equal(Object.keys(native.values).length, new Set(Object.values(native.values)).size, dest)
      }
    }
  }
})

test('四个核心共用分辨率、帧率、阴影、超分和键位，并保留各自的取值范围', () => {
  for (const core of cores) {
    assert.equal(index.resolution[core].values['1920x1080'], '1920x1080')
    assert.equal(index.frame_rate[core].values['60'], '60')
    assert.equal(index.directional_shadow_quality[core].values.high, 'high')
    assert.equal(index.upscaler[core].values.fsr, 'fsr')
    assert.equal(index['control.move_up'][core].key, core === 'larp' ? 'move_up' : 'MoveUp')
  }
  assert.equal(index.resolution.bogdy.key, 'BOGDY_RESOLUTION')
  assert.equal(index.resolution.larp.file, 'settings')
  assert.equal(index.frame_rate.bogdy.values.unlimited, 'unlimited')
  assert.ok(!index.frame_rate.vodka.values.unlimited)
  assert.equal(index.sensitivity.larp.values['1'], '1')
  assert.equal(index.sensitivity.vodka.values['1'], '0.135')
  assert.equal(index.sensitivity.kovak.values['1'], '0.135')
  assert.equal(index.sensitivity.bogdy.values['1'], '0.135')
})

test('统一菜单不提供已移除的样式设置，帧率和分辨率按数值排列', () => {
  for (const id of ['style', 'text', 'see', 'panel_shown', 'skip_intro', 'picture_mode']) {
    assert.ok(!index[id], id)
  }
  assert.match(index.language.description, /启动器和 F10 菜单始终使用简体中文/)
  const rates = index.frame_rate.choices.slice(1).map(c => c.value === 'unlimited' ? Infinity : Number(c.value))
  assert.deepEqual(rates, [...rates].sort((a, b) => a - b))
  const sizes = index.resolution.choices.slice(1).map(c => c.value.split('x').map(Number))
  assert.deepEqual(sizes, [...sizes].sort(([w, h], [w2, h2]) => w2 - w || h2 - h))
})

test('F10 shows only shared everyday actions on five fixed tabs', () => {
  const pages = JSON.parse(readFileSync(new URL('../adapters/quick-menu.json', import.meta.url)))
  assert.deepEqual(pages.map(p => p.group), ['显示', '画质', '镜头', '操作', '键位'])
  assert.ok(pages.every(p => p.items.length && p.items.length <= 7))
  const ids = pages.flatMap(p => p.items)
  assert.equal(ids.length, 26)
  assert.equal(new Set(ids).size, ids.length)
  for (const id of ids) {
    assert.ok(index[id], id)
    assert.ok(['vodka', 'larp', 'kovak', 'bogdy'].every(base => index[id][base]), id)
    assert.ok(!['实验设置', '性能与内存'].includes(index[id].group))
  }
})
