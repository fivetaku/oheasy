import { expect, test } from 'claude-code/testing'

const entries = Array.from({ length: 12 }, (_, i) => ({
  kind: i % 2 ? 'reply' : 'sent',
  role: i % 2 ? 'assistant' : 'user',
  text: `메시지 ${i} — 피클과 주고받은 내용`,
  seq: 100 + i,
  at: 1796000000 + i * 60,
  source: 'claude',
}))

function pane(offset: number, bodyRows: number) {
  return {
    plugin: 'oheasy',
    component: 'Pane',
    requestId: 'oheasy',
    surface: 'terminal',
    props: { title: 'oheasy', isFocused: false, bodyColumns: 50, placement: 'dock', scroll: { offset, bodyRows }, view: {} },
  } as const
}

async function boot($: any, on: any) {
  on('command.register', () => ({ value: { command: 'x' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('ui.scroll', () => ({ value: {} }))
  on('clock.every', () => ({ value: undefined }))
  on('process.hookEnv', () => ({ value: { CLAUDE_PLUGIN_ROOT: '/p' } }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ entries, at: 1796000000 }), stderr: '' } }))
  on('session.start', (_: any, e: any) => ({ cwd: e.cwd }))
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })
}

test('긴 대화면 스크롤바가 보이고 손잡이가 위치를 따라간다', async ($, on) => {
  await boot($, on)
  const top = await $.ui.mount(pane(0, 10))
  const thumbTop = await top.find({ type: 'Text', text: /┃/ })
  expect(thumbTop?.text).toBe('┃')
  await top.unmount()

  const bottom = await $.ui.mount(pane(200, 10))
  expect((await bottom.find({ type: 'Text', text: /│/ }))?.text).toBe('│')
  await bottom.unmount()
})

test('짧은 대화면 스크롤바를 그리지 않는다', async ($, on) => {
  await boot($, on)
  const ui = await $.ui.mount(pane(0, 200))
  expect(await ui.find({ type: 'Text', text: /┃/ })).toBeUndefined()
  await ui.unmount()
})
