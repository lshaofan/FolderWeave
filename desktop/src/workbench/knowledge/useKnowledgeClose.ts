import { createContext, useCallback, useLayoutEffect, useRef, useState } from 'react'
import { registerKnowledgeEditor, acknowledgeKnowledgeFlush } from '../../bridge/hubKnowledge'

export type FlushResult = 'ready' | 'reading' | 'editing' | 'failed' | 'clearing'
type Flush = () => Promise<FlushResult>
type Gate = {
  frozen: boolean
  blocked: () => boolean
  attach: (flush: Flush) => () => void
  onDirty?: (dirty: boolean) => void
}
export const KnowledgeClose = createContext<Gate>({
  frozen: false,
  blocked: () => false,
  attach: () => () => {},
})

// 草稿只写入本机。关窗不应隐式发布编辑，也不能发起另一份工作台变更。
export function useKnowledgeClose(
  enabled: boolean,
  zh: boolean,
  report: (message: string, kind: 'error') => void,
  onDirty?: Gate['onDirty'],
) {
  const editors = useRef(new Set<Flush>())
  const [frozen, setFrozen] = useState(false)
  const token = useRef<string | undefined>(undefined)
  const local = useRef(false)
  const active = useRef(false)
  const messages = useRef({ zh, report })
  messages.current = { zh, report }
  const blocked = useCallback(() => local.current || !!token.current, [])
  const attach = useCallback((flush: Flush) => {
    editors.current.add(flush)
    return () => {
      editors.current.delete(flush)
    }
  }, [])
  const warn = useCallback((why: FlushResult) => {
    const { zh, report } = messages.current
    if (why === 'reading')
      report(
        zh
          ? '附件仍在读取，请稍后关闭或取消读取。'
          : 'Wait for attachment reading to finish or cancel it before closing.',
        'error',
      )
    else if (why === 'editing') report(zh ? '请完成输入后再关闭。' : 'Finish editing before closing.', 'error')
    else if (why === 'clearing')
      report(zh ? '请先完成草稿清理或继续编辑。' : 'Finish draft cleanup or resume editing first.', 'error')
    else if (why === 'failed')
      report(
        zh
          ? '草稿未能写入本机，请保留窗口并重试。'
          : 'Could not save the local draft. Keep the window open and try again.',
        'error',
      )
  }, [])
  const flushAll = useCallback(async () => {
    const results = await Promise.all([...editors.current].map((flush) => flush()))
    const why = results.find((result) => result !== 'ready') ?? 'ready'
    warn(why)
    return why === 'ready'
  }, [warn])
  const beforeClose = useCallback(
    async (action: () => void | Promise<void>) => {
      if (blocked()) return
      local.current = true
      setFrozen(true)
      try {
        if ((await flushAll()) && active.current && !token.current) await action()
      } catch {
        warn('failed')
      } finally {
        local.current = false
        if (active.current) setFrozen(blocked())
      }
    },
    [blocked, flushAll, warn],
  )
  const beforeLeave = useCallback(
    (go: () => void) => {
      // 只有当前挂载着编辑器时才需要拦截；其余页面维持同步跳转。
      if (!editors.current.size) go()
      else void beforeClose(go)
    },
    [beforeClose],
  )
  useLayoutEffect(() => {
    active.current = true
    if (!enabled)
      return () => {
        active.current = false
      }
    const resume = () => {
      token.current = undefined
      setFrozen(blocked())
    }
    const request = async (e: Event) => {
      const id = (e as CustomEvent<{ token: string }>).detail?.token
      if (!id || typeof id !== 'string' || token.current === id) return
      token.current = id
      setFrozen(true)
      const ok = await flushAll()
      if (!active.current || token.current !== id) return
      try {
        await acknowledgeKnowledgeFlush(id, ok)
      } catch {
        if (active.current && token.current === id) warn('failed')
      }
    }
    window.addEventListener('folderweave-knowledge-flush', request)
    window.addEventListener('folderweave-knowledge-resume', resume)
    void registerKnowledgeEditor(true).catch(() => {
      if (active.current) {
        const { zh, report } = messages.current
        report(
          zh
            ? '无法启用关窗保护，请在退出前保存知识页。'
            : 'Close protection unavailable. Save knowledge pages before quitting.',
          'error',
        )
      }
    })
    return () => {
      active.current = false
      token.current = undefined
      window.removeEventListener('folderweave-knowledge-flush', request)
      window.removeEventListener('folderweave-knowledge-resume', resume)
      void registerKnowledgeEditor(false).catch(() => {})
    }
  }, [enabled, blocked, flushAll, warn])
  return { gate: { frozen, blocked, attach, onDirty }, beforeClose, beforeLeave }
}
