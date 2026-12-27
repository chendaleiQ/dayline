import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const rows = JSON.parse(readFileSync(new URL('../catalog.json', import.meta.url)))
const index = Object.fromEntries(rows.map(row => [row.id, row]))
const unifiedCores = ['vodka', 'larp', 'kovak']
const cores = [...unifiedCores, 'darner']

test('每个设置和键位在一个核心中只写入一次，且没有空选项', () => {
  const engines = JSON.parse(readFileSync(new URL('../adapters/engines.json', import.meta.url)))
  assert.deepEqual(engines.map(engine => engine.id), cores)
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

test('三个核心共用分辨率、帧率、阴影、超分和键位，并保留各自的取值范围', () => {
  for (const core of unifiedCores) {
    assert.equal(index.resolution[core].values['1920x1080'], '1920x1080')
    assert.equal(index.frame_rate[core].values['60'], '60')
    assert.equal(index.directional_shadow_quality[core].values.high, 'high')
    assert.equal(index.upscaler[core].values.fsr, 'fsr')
    assert.equal(index['control.move_up'][core].key, core === 'larp' ? 'move_up' : 'MoveUp')
  }
  assert.equal(index.resolution.darner.file, 'settings')
  assert.equal(index.resolution.darner.values['1920x1080'], '1920x1080')
  assert.equal(index.frame_rate.darner.values['120'], '120')
  assert.equal(index.console.darner.file, 'arg')
  assert.equal(index.console.darner.key, '--console')
  assert.equal(index.frame_generator.darner.values.xess, 'xess')
  assert.equal(index.draw_scale.darner.key, 'draw_distance')
  assert.equal(index.dlss_preset.darner.values.M, 'm')
  assert.equal(index.resolution.larp.file, 'settings')
  assert.ok(!index.frame_rate.vodka.values.unlimited)
  assert.equal(index.frame_rate.vodka.values['120'], '120')
  assert.equal(index.upscaler_sharpener.vodka.values.nis, 'nis')
  assert.equal(index.upscaler_sharpener.choices.find(c => c.value === 'nis').label, 'NIS')
  for (const core of ['larp', 'kovak']) {
    assert.ok(!index.frame_rate[core].values['120'])
    assert.ok(!index.upscaler_sharpener[core]?.values.nis)
  }
  assert.equal(index.sensitivity.larp.values['1'], '1')
  assert.equal(index.sensitivity.vodka.values['1'], '0.135')
  assert.equal(index.sensitivity.kovak.values['1'], '0.135')
})

test('VODKA 的新增图形设置和飞行开关只写入支持它们的核心', () => {
  for (const id of ['frame_pacing', 'color_filter', 'neural_rendering_passes', 'neural_rendering_style',
    'neural_rendering_strength', 'neural_rendering_detail', 'neural_rendering_local_tone',
    'neural_rendering_skin_detail', 'neural_rendering_auto_mask', 'neural_rendering_preset']) {
    const row = index[id]
    assert.equal(row.vodka.file, 'settings')
    assert.equal(row.vodka.key, id)
    assert.deepEqual(unifiedCores.filter(core => row[core]), ['vodka'])
    assert.match(row.description, /[一-龥]/)
  }
  for (const [id, key] of [['aircraft_bumper_yaw', 'AircraftBumperYaw'], ['aircraft_tenkeyless', 'AircraftTenkeyless']]) {
    assert.deepEqual(index[id].vodka, {file: 'controls', key, values: {default: 'default', off: '0', on: '1'}})
    assert.deepEqual(unifiedCores.filter(core => index[id][core]), ['vodka'])
  }
})

test('VODKA 复用 LARP 的三个飞行键位，只有 VODKA 的飞机开火限制为单键', () => {
  for (const [key, action] of [['flight_roll_left', 'AircraftRollLeft'], ['flight_roll_right', 'AircraftRollRight'], ['flight_fire', 'AircraftFire']]) {
    const row = index['control.' + key]
    assert.equal(row.default, '')
    assert.deepEqual(row.vodka, {file: 'controls', key: action, single: key === 'flight_fire'})
    assert.deepEqual(row.larp, {file: 'controls', key, single: false})
    assert.ok(!row.kovak)
  }
})

test('LARP 支持 45 个常规键位和 5 个附加键，不冒用其他核心的独立动作', () => {
  const larp = rows.filter(row => row.kind === 'key' && row.larp)
  assert.equal(larp.length, 50)
  for (const key of ['melee', 'confirm', 'cancel', 'pause', 'map']) {
    const row = index['control.' + key]
    assert.deepEqual(row.larp, {file: 'controls', key, single: false})
    assert.equal(row.default, '')
    assert.deepEqual(cores.filter(core => row[core]), ['larp'])
  }
  for (const key of ['auto_sprint', 'quick_throw', 'switch_shoulder', 'dive', 'vehicle_aim']) {
    assert.ok(!index['control.' + key].larp)
  }
})

test('保留统一视角与性能面板，分开保存 LARP 的视角权限', () => {
  for (const key of ['first_person_key', 'menu_key', 'panel_key']) assert.equal(index[key], undefined)
  assert.equal(index.first_person.larp.key, 'LARP_FIRST_PERSON')
  assert.equal(index.first_person.larp.values.on, 'on')
  for (const key of ['first_person_on_foot', 'first_person_vehicle', 'upscaler_stabilise']) {
    assert.equal(index[key].larp.key, key)
    assert.equal(index[key].vodka, undefined)
  }
  for (const key of ['texture_sharpness', 'anisotropic_filtering', 'raw_reflections', 'full_reflections']) {
    assert.equal(index[key].vodka.key, key)
    assert.equal(index[key].larp, undefined)
  }
  assert.equal(index.perf_overlay.vodka.key, 'LARP_PERF_OVERLAY')
  assert.deepEqual(index.perf_overlay.vodka.values, index.perf_overlay.larp.values)
})

test('统一菜单不提供已移除的样式设置，帧率和分辨率按数值排列', () => {
  for (const id of ['style', 'text', 'see', 'panel_shown', 'skip_intro', 'picture_mode', 'panel_key', 'panel_corner', 'panel_color', 'panel_opacity', 'panel_small_detail']) {
    assert.ok(!index[id], id)
  }
  for (const core of unifiedCores) {
    for (const key of ['perf_overlay', 'panel_scale', 'hide_pipeline_banner']) assert.ok(index[key][core])
  }
  assert.doesNotMatch(index.perf_alerts.description, /F11/)
  assert.match(index.language.description, /启动器和 F10 菜单始终使用简体中文/)
  const rates = index.frame_rate.choices.slice(1).map(c => Number(c.value))
  assert.deepEqual(rates, [...rates].sort((a, b) => a - b))
  const sizes = index.resolution.choices.slice(1).map(c => c.value.split('x').map(Number))
  assert.deepEqual(sizes, [...sizes].sort(([w, h], [w2, h2]) => w2 - w || h2 - h))
})

test('F10 groups shared everyday actions under five headings in one list', () => {
  const pages = JSON.parse(readFileSync(new URL('../adapters/quick-menu.json', import.meta.url)))
  assert.deepEqual(pages.map(p => p.group), ['显示', '画质', '镜头', '操作', '键位'])
  assert.ok(pages.every(p => p.items.length && p.items.length <= 8))
  for (const key of ['control.shoot_key', 'control.aim_key']) {
    assert.ok(pages.at(-1).items.includes(key))
  }
  const ids = pages.flatMap(p => p.items)
  assert.equal(ids.length, 23)
  for (const key of ['resolution','hdr','prompts','ds_triggers','ds_haptics']) {
    assert.ok(index[key] && !ids.includes(key), key)
  }
  for (const key of ['sensitivity','invert_y','display_mode','frame_rate','gamma','first_person','upscaler']) {
    assert.ok(ids.includes(key), key)
  }
  assert.equal(new Set(ids).size, ids.length)
  for (const id of ids) {
    assert.ok(index[id], id)
    assert.ok(unifiedCores.every(base => index[id][base]), id)
    assert.ok(!['实验设置', '性能与内存'].includes(index[id].group))
  }
})
