export type CommandResult = void | boolean | Promise<void | boolean>
export type CommandTarget = {
  // 使用宿主或领域标识。临时目标省略 id，不进入最近和收藏。
  id?: string
  label: string
  detail?: string
  keywords?: readonly string[]
  run: () => CommandResult
}

export const targetId = (id: unknown): id is string =>
  typeof id === 'string' && /^[A-Za-z0-9:_-]{1,192}$/.test(id)
export type PaletteMode = 'commands' | 'quick' | 'switch' | 'settings'

export type LayoutCommands = {
  active: boolean
  canFind: boolean
  find: () => void
  canRestore: boolean
  restoreLatest: () => CommandResult
  restoreTab: (key: string) => CommandResult
  selectTab: (key: string) => CommandResult
  load: () => Promise<{ open: CommandTarget[]; closed: CommandTarget[]; failed?: boolean }>
}
