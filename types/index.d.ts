export type Entry = {
  kind: 'sent' | 'reply' | 'progress' | 'card'
  bot?: string
  role: string
  text: string
  seq?: number | null
  at?: number | null
  source?: string
  card_kind?: string
  state?: string | null
  options?: string[]
  service?: string | null
  ok?: boolean
  id?: string | null
  files?: { kind: string; label: string; mime?: string | null; uri: string }[]
}
export type Feed = { entries: Entry[]; error: string | null; updatedAt: number; busy: boolean }

declare module 'claude-code' {
  interface PluginState {
    oheasy: { feed: Shaped<Feed>; draft: Shaped<string>; active: Shaped<boolean>; paneCols: Shaped<number>; top: Shaped<number>; target: Shaped<string> }
  }
}
