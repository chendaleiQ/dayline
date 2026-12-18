const paths = {
  play: 'M7 4.6a1 1 0 0 1 1.5-.86l12 7.4a1 1 0 0 1 0 1.72l-12 7.4a1 1 0 0 1-1.5-.86Z',
  stop: 'M6 5h12q1 0 1 1v12q0 1-1 1H6q-1 0-1-1V6q0-1 1-1Z',
  home: 'M3 10 12 3l9 7v9q0 2-2 2h-4v-7H9v7H5q-2 0-2-2Z',
  settings: 'M3 7h4m5 0h9M3 17h9m5 0h4M7 7a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0m5 10a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0',
  keyboard: 'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM6 9h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M6 12h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8',
  mods: 'M12 2 3 7v10l9 5 9-5V7ZM3 7l9 5 9-5m-9 5v10M7.5 4.5l9 5',
  saves: 'M3 4h18v5H3Zm1.5 5v11h15V9M10 13h4',
  logs: 'M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM6 9l3 3-3 3m6 0h5',
  folder: 'M3 7V5q0-1 1-1h6l2 3h8q1 0 1 1v3M3 7v12h16l3-9H6L3 19',
  sun: 'M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4 19 5M7.5 12a4.5 4.5 0 1 0 9 0 4.5 4.5 0 1 0-9 0',
  moon: 'M20.8 14a9 9 0 0 1-11-11 9.2 9.2 0 1 0 11 11Z',
  plus: 'M5 12h14M12 5v14',
  close: 'M6 6l12 12M6 18 18 6',
  minimize: 'M6 12h12',
  maximize: 'M6 6h12v12H6Z',
  restore: 'M5 9h10v10H5ZM9 9V5h10v10h-4',
  back: 'M9 6l-6 5 6 5M3 11h11a5 5 0 0 1 0 10h-2',
  right: 'M9 6l6 6-6 6',
  down: 'M6 9l6 6 6-6',
  search: 'M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0m12 5 6 6',
  display: 'M4 4h16q2 0 2 2v9q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM12 17v4m-5 0h10',
  copy: 'M9 8h11v13H9ZM5 16H3V3h11v2',
  check: 'M4 12l5 5L20 6',
  trash: 'M3 6h18M7 6l1-3h8l1 3M5 6l1 15h12l1-15M10 10v7m4-7v7',
  edit: 'm4 15 12-12 5 5-12 12-6 1Zm9-9 5 5',
  refresh: 'M20 5v6h-6m6-1A8 8 0 1 0 19 16',
  snapshot: 'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
  gamepad: 'M8 6h8q4 0 5 6l1 5q-1 5-6-1H8q-5 6-6 1l1-5q1-6 5-6ZM8 9v4m-2-2h4m5 1h.2m2-2h.2',
}

export type Icon = keyof typeof paths
export function icon(name: Icon) {
  return `<svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20" fill="${name === 'play' || name === 'stop' ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[name]}"/></svg>`
}

export function escapeHtml(value: unknown) {
  return String(value ?? '').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;')
}
