// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, expect, it, vi } from 'vitest'
import inbox from '../../../tests/inbox-v1.json'
import graph from '../../../tests/graph-search-v1.json'
import { applyInbox, readInbox } from '../bridge/inbox'
import { applyGraph } from '../bridge/graph'
import { graphSearch, resolveHit, useGraphSearch } from '../bridge/graphSearch'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const host=vi.mocked(invoke)
afterEach(()=>{cleanup();host.mockReset()})

it('收集箱 v1 与宿主共享主动输入、修订冲突和拒绝未知版本的契约',async()=>{
  const {capture,view,stale,classify}=inbox
  host.mockResolvedValueOnce(view).mockRejectedValueOnce(stale).mockResolvedValueOnce({...view,version:2})
  const saved=await applyInbox('session','0',{op:'capture',format:'code',content:capture.content})
  expect(host).toHaveBeenCalledWith('inbox_apply',{version:1,session:'session',revision:'0',edit:capture})
  expect(saved).toEqual(view)
  await expect(applyInbox('session','0',{...classify,op:'classify'})).rejects.toEqual(stale)
  await expect(readInbox('session')).rejects.toMatchObject({code:'UNSUPPORTED_VERSION'})
})

it('画布 v1 按同一命中重验、反查，写入智能文件夹只传标识',async()=>{
  const {query,result,exact,smart,backlinks}=graph
  host.mockResolvedValueOnce(result).mockResolvedValueOnce(result).mockResolvedValueOnce(result)
    .mockResolvedValueOnce(null).mockResolvedValueOnce({...result,version:2})
  const page=await graphSearch('s',query)
  expect(page).toEqual(result)
  expect(await resolveHit('s',page.hits[0]!)).toEqual(result.hits[0])
  expect(host).toHaveBeenCalledWith('graph_search',expect.objectContaining({exact}))
  await graphSearch('s','',backlinks,'sub')
  expect(host).toHaveBeenCalledWith('graph_search',expect.objectContaining({version:1,backlinks,subscriptionId:'sub'}))
  await applyGraph({session:'s',cursor:'cur',canvasId:exact.canvasId},exact.revision,null,{...smart,op:'smart'})
  expect(host).toHaveBeenCalledWith('graph_apply',expect.objectContaining({edit:smart}))
  await expect(graphSearch('s',query)).rejects.toMatchObject({code:'UNSUPPORTED_VERSION'})
})

it('异步图失效只影响命中的订阅，失效和卸载都释放观察',async()=>{
  host.mockImplementation(async name=>name==='graph_search'?graph.result:undefined)
  const hook=renderHook(()=>useGraphSearch('s',graph.query,vi.fn()))
  await waitFor(()=>expect(hook.result.current.hits).toEqual(graph.result.hits))
  const subscriptionId=(host.mock.calls[0]![1] as {subscriptionId:string}).subscriptionId
  function invalidate(id:string){
    act(()=>{window.dispatchEvent(new CustomEvent('folderweave-graph-search',{detail:{subscriptionId:id}}))})
  }
  invalidate('unrelated')
  expect(hook.result.current.hits).toHaveLength(1)
  invalidate(subscriptionId)
  expect(hook.result.current.hits).toHaveLength(0)
  expect(host).toHaveBeenCalledWith('graph_search_cancel',{version:1,session:'s',subscriptionId})
  await waitFor(()=>expect(hook.result.current.hits).toHaveLength(1))
  hook.unmount()
  expect(host.mock.calls.filter(([name])=>name==='graph_search_cancel')).toHaveLength(2)
})
