import { half } from "./sub/more.mjs"
WorkerScript.onMessage = m => WorkerScript.sendMessage(half(m.n))
