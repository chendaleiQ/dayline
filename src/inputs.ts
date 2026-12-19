import { escapeHtml as e } from './icons'
import { keycap, keyLabel, mouseKeys } from './keycaps'
import { keyName, reservedHotkey } from './model'

export function promptAction(title: string, body: string, options: [string, string][], initial?: string): Promise<[string, string]> {
  const modal = document.createElement('dialog')
  modal.setAttribute('aria-label', title)
  modal.innerHTML = `<form method="dialog"><h2>${e(title)}</h2><p>${e(body)}</p>
    ${initial == null ? '' : `<input id="profile-name" aria-label="方案名称" value="${e(initial)}" maxlength="40" autofocus>`}
    <div class="actions">${options.map(([id, text]) => `<button value="${id}" class="${id === 'delete' ? 'danger' : 'primary'}">${e(text)}</button>`).join('')}
    <button value="" ${initial == null ? 'autofocus' : ''}>取消</button></div></form>`
  return openModal(modal)
}

function openModal(modal: HTMLDialogElement): Promise<[string, string]> {
  document.body.append(modal)
  return new Promise(resolve => {
    modal.addEventListener('close', () => {
      resolve([modal.returnValue, modal.querySelector('input')?.value ?? ''])
      modal.remove()
    }, {once: true})
    modal.showModal()
    modal.querySelector('input')?.select()
  })
}

export async function captureKey(label: string) {
  const modal = document.createElement('dialog')
  modal.setAttribute('aria-label', label)
  modal.innerHTML = `<form method="dialog"><h2>${e(label)}</h2>
    <p>按下键盘按键，或在虚线框内按下鼠标按键。</p>
    <div class="capture" tabindex="0" autofocus aria-live="polite">等待输入…</div>
    <div class="mouse-options" role="group" aria-label="直接选择鼠标按键">
      ${mouseKeys.map(({token}) => `<button value="${token}" aria-label="${keyLabel(token)}">${keycap(token)}</button>`).join('')}
    </div>
    <div class="actions"><button value="Tab">绑定 Tab</button><button value="Esc">绑定 Esc</button><button value="">取消</button></div></form>`
  modal.addEventListener('keydown', event => {
    if (event.key === 'Escape' || event.key === 'Tab' || event.target instanceof HTMLButtonElement) return
    event.preventDefault()
    if (reservedHotkey(event.code)) {
      area.textContent = event.code === 'F9' ? 'F9 用于性能面板，请按其他键'
        : event.code === 'F10' ? 'F10 用于游戏设置，请按其他键' : '游戏已占用这个快捷键，请按其他键'
      return
    }
    const token = keyName(event.code, event.key)
    if (token && !event.repeat) modal.close(token)
  })
  modal.addEventListener('contextmenu', event => event.preventDefault())
  const area = modal.querySelector<HTMLElement>('.capture')!
  area.onmousedown = event => {
    event.preventDefault()
    const token = mouseKeys.find(key => key.button === event.button)?.token
    if (token) modal.close(token)
  }
  return (await openModal(modal))[0]
}

function moveFocus(dx: number, dy: number) {
  const root = document.querySelector('dialog[open]') ?? document
  const items = [...root.querySelectorAll<HTMLElement>('button:enabled,select:enabled,input:enabled,pre[tabindex]')]
    .filter(item => item.getClientRects().length && !item.closest('[inert]'))
  const active = document.activeElement
  if (!(active instanceof HTMLElement) || !items.includes(active)) {
    items[0]?.focus()
    return
  }
  if (dx && active instanceof HTMLSelectElement) {
    const options = [...active.options].filter(opt => !opt.disabled)
    if (!options.length) return
    const index = options.findIndex(opt => opt.selected)
    active.value = options[(index + dx + options.length) % options.length].value
    active.dispatchEvent(new Event('change', { bubbles: true }))
    return
  }
  const origin = active.getBoundingClientRect()
  const candidates = items.map(item => {
    const box = item.getBoundingClientRect()
    const x = (box.left + box.right - origin.left - origin.right) / 2
    const y = (box.top + box.bottom - origin.top - origin.bottom) / 2
    const ahead = x * dx + y * dy
    const drift = Math.abs(y * dx - x * dy)
    return {item, score: ahead > 4 ? ahead + 2.8 * drift : Infinity}
  }).filter(item => Number.isFinite(item.score)).sort((a,b) => a.score - b.score)
  if (candidates.length) candidates[0].item.focus()
  else active.closest('#page')?.scrollBy(0, dy * 200)
}

export function inputs(go: (page: number) => void, goRelative: (delta: number) => void, padChanged: (active: boolean) => void) {
  document.addEventListener('keydown', event => {
    if (document.querySelector('dialog[open]') || event.isComposing || event.defaultPrevented) return
    if ((event.ctrlKey || event.metaKey) && /^[1-7]$/.test(event.key)) {
      event.preventDefault()
      go(Number(event.key) - 1)
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault()
      if (!document.querySelector('#search')) go(1)
      document.querySelector<HTMLInputElement>('#search')?.focus()
    } else if (event.target instanceof HTMLButtonElement && event.key.startsWith('Arrow')) {
      event.preventDefault()
      moveFocus(Number(event.key === 'ArrowRight') - Number(event.key === 'ArrowLeft'),
        Number(event.key === 'ArrowDown') - Number(event.key === 'ArrowUp'))
    }
  })
  let previous = new Set<number>()
  let connected = false
  let repeatAt = 0
  window.setInterval(() => {
    if (document.hidden || !document.hasFocus() || !navigator.getGamepads) return
    const pad = [...navigator.getGamepads()].find(p => p?.connected && p.mapping === 'standard')
    if (!!pad !== connected) padChanged(connected = !!pad)
    if (!pad) { previous.clear(); return }
    const down = new Set(pad.buttons.flatMap((b,i) => b.pressed ? [i] : []))
    if (Math.abs(pad.axes[0]) > .6) down.add(pad.axes[0] < 0 ? 14 : 15)
    if (Math.abs(pad.axes[1]) > .6) down.add(pad.axes[1] < 0 ? 12 : 13)
    for (const key of down) {
      const repeat = previous.has(key)
      if (repeat && (key < 12 || key > 15 || performance.now() < repeatAt)) continue
      const modal = document.querySelector<HTMLDialogElement>('dialog[open]')
      if (key >= 12 && key <= 15) {
        moveFocus([0,0,-1,1][key-12], [-1,1,0,0][key-12])
        repeatAt = performance.now() + (repeat ? 145 : 380)
      } else if (key === 0 && document.activeElement instanceof HTMLButtonElement) document.activeElement.click()
      else if (key === 1) modal ? modal.close() : go(0)
      else if (!modal && (key === 4 || key === 5)) goRelative(key === 4 ? -1 : 1)
    }
    previous = down
  }, 40)
}
