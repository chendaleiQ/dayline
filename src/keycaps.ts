import { decodeKey } from './model'
import { escapeHtml as e } from './icons'

// MouseEvent.button numbers differ from the game's Mouse1…Mouse5 order.
export const mouseKeys = [
  { token: 'Mouse1', button: 0, text: '左键' },
  { token: 'Mouse2', button: 2, text: '右键' },
  { token: 'Mouse3', button: 1, text: '中键' },
  { token: 'Mouse4', button: 3, text: '侧键 4' },
  { token: 'Mouse5', button: 4, text: '侧键 5' },
]

function mouseIcon(token: string) {
  const fill = (part: string) => part === token ? 'var(--accent)' : 'currentColor'
  const side = token === 'Mouse4' || token === 'Mouse5'
  return `<svg aria-hidden="true" class="mouse" viewBox="0 0 28 30" fill="none">
    <rect x="6" y="1.5" width="20" height="27" rx="10" stroke="currentColor" stroke-width="1.6"/>
    <path d="M6 14h20M16 2v12" stroke="currentColor" stroke-width="1.3"/>
    ${token === 'Mouse1' ? '<path fill="var(--accent)" d="M5.2 14.65V11.5A10.8 10.8 0 0 1 16 .7v13.95Z"/>' : ''}
    ${token === 'Mouse2' ? '<path fill="var(--accent)" d="M26.8 14.65V11.5A10.8 10.8 0 0 0 16 .7v13.95Z"/>' : ''}
    <rect x="13" y="4" width="6" height="9" rx="3" fill="${fill('Mouse3')}" stroke="var(--raised)" stroke-width="1.4"/>
    ${side ? `<rect x=".5" y="6" width="3.5" height="8" rx="1.75" fill="${fill('Mouse5')}"/>
      <rect x=".5" y="16" width="3.5" height="8" rx="1.75" fill="${fill('Mouse4')}"/>` : ''}
  </svg>`
}

const special = new Map([
  ['up', ['↑', '方向键上']], ['down', ['↓', '方向键下']],
  ['left', ['←', '方向键左']], ['right', ['→', '方向键右']],
  ['space', ['空格', '空格']], ['enter', ['Enter', '回车']],
  ['backspace', ['Backspace', '退格']], ['capslock', ['Caps Lock', '大写锁定']],
])

function parts(token: string) {
  const keys = token.split('+')
  return (keys.every(Boolean) ? keys : [token]).map(part => {
    const key = decodeKey(part)
    const mouse = mouseKeys.find(item => item.token.toLowerCase() === key.toLowerCase())
    if (mouse) return { mouse, text: mouse.text, label: '鼠标' + mouse.text }
    const [text, label] = special.get(key.toLowerCase()) ?? [key, key]
    return { mouse, text, label }
  })
}

export function keyLabel(token: string) {
  return parts(token).map(part => part.label).join(' + ')
}

export function keycap(token: string) {
  return parts(token).map(({mouse, text}) => mouse
    ? `<span class="mouse-key">${mouseIcon(mouse.token)}${text}</span>`
    : `<span class="keycap">${e(text)}</span>`).join('<span aria-hidden="true">+</span>')
}
