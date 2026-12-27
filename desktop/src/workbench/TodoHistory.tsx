import { useEffect, useState } from 'react'
import type { HubTodo } from '../bridge/hub'
import { readTodoHistory, type TodoEvent } from '../bridge/todoHistory'

const labels = new Map<string,[string,string]>([
  ['todo.created',['创建待办','Created']], ['todo.updated',['更新内容','Updated']],
  ['todo.reconnected',['重新关联','Reconnected']], ['todo.upgraded',['升级为任务','Upgraded to task']],
  ['todo.completed',['标为完成','Completed']], ['todo.reopened',['重新打开','Reopened']],
  ['added',['添加子待办','Added subtask']], ['removed',['移除子待办','Removed subtask']],
  ['renamed',['修改子待办','Renamed subtask']], ['completed',['完成子待办','Completed subtask']],
  ['reopened',['重新打开子待办','Reopened subtask']],
])

export function TodoHistory({session,spaceId,revision,todo,zh}:{
  session:string; spaceId:string; revision:number; todo:HubTodo; zh:boolean
}) {
  const [history,setHistory] = useState<TodoEvent[] | null>()
  const [attempt,retry] = useState(0)
  useEffect(()=>{
    let active = true
    void readTodoHistory(session,{spaceId,expectedRevision:revision,todoId:todo.id})
      .then(items=>{if (active) setHistory(items)},()=>{if (active) setHistory(null)})
    return ()=>{active=false}
  },[session,spaceId,revision,todo.id,attempt])
  const label = (code:string) => labels.get(code)?.[zh?0:1] ?? (zh?'更新':'Updated')
  const subtasks = new Map(todo.subtasks.map(s=>[s.id,s.title]))
  const removed = new Map<string,number>()
  return <section>
    <h2>{zh?'变更历史':'History'}</h2>
    {history === undefined ? <span role="status">{zh?'正在读取…':'Loading…'}</span> :
      history === null ? <div role="alert">{zh?'历史暂不可用。':'History unavailable. '}
        <button className="hub-btn" onClick={()=>{ setHistory(undefined); retry(n=>n+1) }}>{zh?'重试':'Retry'}</button></div> :
      !history.length ? (zh?'暂无记录':'No changes yet') :
      <ol className="hub-todo-events">{history.map((event,index)=><li key={index}>
        <time>{new Date(event.at).toLocaleString(zh?'zh-CN':'en')}</time> {label(event.reason)}
        {event.subtaskChanges.map((change,i)=>{
          if (!subtasks.has(change.id) && !removed.has(change.id)) removed.set(change.id,removed.size+1)
          return <div key={i}>{label(change.action)} · {subtasks.get(change.id) ?? (zh?'已移除 #':'Removed #')+removed.get(change.id)}</div>
        })}
      </li>)}</ol>}
  </section>
}
