import { useLayoutEffect, useState } from 'react'
import { hubContactReviews, type ProjectReview } from '../bridge/contacts'
import type { SearchJump } from '../bridge/hubSearch'

export type SearchSelection = Pick<SearchJump, 'id' | 'hitId'>
// 页面先清除原筛选或展开已完成组，再等真实目标入树。标题不参与定位。
export function useSearchSelection(target?: SearchSelection) {
  useLayoutEffect(() => {
    if (!target) return
    let current: HTMLElement | undefined
    const observer = new MutationObserver(focus)
    function focus() {
      current = Array.from(document.querySelectorAll<HTMLElement>('[data-search-object]'))
        .find(node => node.dataset.searchObject === target!.id)
      if (!current) return
      observer.disconnect()
      current.setAttribute('data-search-current', 'true')
      current.focus({ preventScroll: true })
      current.scrollIntoView?.({ block: 'center' })
    }
    observer.observe(document.body, { childList: true, subtree: true })
    focus()
    return () => {
      observer.disconnect()
      current?.removeAttribute('data-search-current')
    }
  }, [target])
}

export function SearchReview({ session, spaceId, target, zh, back }: {
  session: string; spaceId: string; target: SearchJump; zh: boolean; back: () => void
}) {
  const [detail, setDetail] = useState<ProjectReview | null>()
  useLayoutEffect(() => {
    let active = true
    void hubContactReviews(session, { spaceId, projectId: target.projectId!, expectedRevision: target.revision })
      .then(items => { if (active) setDetail(items.find(row => row.id === target.id) ?? null) })
      .catch(() => { if (active) setDetail(null) })
    return () => { active = false }
  }, [session, spaceId, target])
  return <section className="hub-page">
    <header className="hub-topbar">
      <button className="hub-btn" onClick={back}>{zh ? '返回项目' : 'Back to project'}</button>
      <h1 className="hub-title">{zh ? '评审' : 'Review'}</h1>
    </header>
    <article className="hub-card hub-search-review">
      {detail === undefined ? (zh ? '正在读取…' : 'Loading…') : detail
        ? <><h2>{detail.title}</h2><p>{detail.stage}</p><small>{detail.id}</small></>
        : <span role="alert">{zh ? '此评审暂不可用，请重新检索。' : 'Review unavailable. Search again.'}</span>}
    </article>
  </section>
}
