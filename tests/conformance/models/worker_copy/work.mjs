let count = 0
WorkerScript.onMessage = (m) => {
    m.arr.push(9)
    WorkerScript.sendMessage({arr:m.arr,n:++count,date:m.date,scope:typeof worker,empty:undefined})
    m.arr.push(8)
}
