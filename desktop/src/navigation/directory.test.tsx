// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../../tests/directory-links-v1.json'
import { useDirectoryLinks } from '../bridge/directoryLinks'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const host=vi.mocked(invoke)
afterEach(()=>{cleanup();host.mockReset()})

it('目录反链按当前修订和订阅读取，切换附件或撤权即清空，迟到结果不能重现',async()=>{
  const {request,result,attachments,conflict}=fixture
  let resolve!:(data:unknown)=>void
  const delayed=new Promise(ok=>{resolve=ok})
  const replies=[result,delayed,attachments,Promise.resolve(conflict)]
  host.mockImplementation(async cmd=>{
    if(cmd!=='directory_links')return
    const value=await replies.shift()
    if(value===conflict)throw value
    return value
  })
  const hook=renderHook(({kind}:{kind:'attachments'|'backlinks'})=>
    useDirectoryLinks(request.session,{...fixture.source,revision:request.revision,kind},vi.fn()),
    {initialProps:{kind:'backlinks' as 'attachments'|'backlinks'}})
  await waitFor(()=>expect(hook.result.current.hits).toEqual(result.hits))
  expect(host).toHaveBeenCalledWith('directory_links',{...request,subscriptionId:expect.any(String)})
  const subscriptionId=(host.mock.calls[0]![1] as {subscriptionId:string}).subscriptionId
  act(()=>window.dispatchEvent(new CustomEvent('folderweave-graph-search',{detail:{subscriptionId}})))
  expect(hook.result.current.hits).toHaveLength(0)
  await waitFor(()=>expect(replies.length).toBe(2))
  hook.rerender({kind:'attachments'})
  await waitFor(()=>expect(hook.result.current.hits).toEqual(attachments.hits))
  await act(async()=>resolve(result))
  expect(hook.result.current.hits).toEqual(attachments.hits)
  act(()=>window.dispatchEvent(new CustomEvent('folderweave-change',{detail:{kind:'rules'}})))
  expect(hook.result.current.hits).toHaveLength(0)
  await waitFor(()=>expect(hook.result.current.failed).toBe(true))
  expect(host).toHaveBeenCalledWith('graph_search_cancel',{version:1,session:request.session,subscriptionId})
})
