import { useLayoutEffect, useRef } from 'react'

// 同一页切换不同清单时容器仍然存在。仅在换页时复位，不随输入或读取回执抢焦点。
export function useDeliveryFocus(step:unknown, change?:unknown) {
  const ref = useRef<HTMLElement>(null)
  useLayoutEffect(()=>{
    const page = ref.current?.closest<HTMLElement>('.project-delivery')
    if (page) page.scrollTop = 0
    ref.current?.focus({preventScroll:true})
  },[step,change])
  return ref
}
