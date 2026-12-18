import type { Window } from '@tauri-apps/api/window'
import { icon, type Icon } from './icons'

type LauncherWindow = Pick<Window, 'minimize' | 'toggleMaximize' | 'close' | 'isMaximized' | 'onResized'>

export function mountTitlebar(bar: HTMLElement, win: LauncherWindow, report: (error: unknown) => void) {
  function label(button: HTMLButtonElement, name: string, glyph: Icon) {
    if (button.title === name) return
    button.title = name
    button.setAttribute('aria-label', name)
    button.innerHTML = icon(glyph)
  }

  function control(name: string, glyph: Icon, action: () => Promise<void>) {
    const button = bar.ownerDocument.createElement('button')
    button.type = 'button'
    button.className = glyph
    label(button, name, glyph)
    button.onclick = () => action().catch(report)
    bar.append(button)
    return button
  }

  control('最小化', 'minimize', () => win.minimize())
  const maximize = control('最大化', 'maximize', () => win.toggleMaximize())
  // Route through Rust's CloseRequested handler so a running game stays alive.
  control('关闭窗口', 'close', () => win.close())

  let revision = 0
  function syncMaximized() {
    const current = ++revision
    win.isMaximized().then(full => {
      if (current !== revision) return
      if (full) label(maximize, '还原', 'restore')
      else label(maximize, '最大化', 'maximize')
    }).catch(report)
  }
  // Also covers titlebar double-clicks and Windows keyboard shortcuts.
  void win.onResized(syncMaximized).then(syncMaximized).catch(report)
}
