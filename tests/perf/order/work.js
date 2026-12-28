.pragma library
// What programs ask of the language's own library, over and over in little pieces.
"use strict"

class Day {
    #events = []
    constructor(date) { this.date = date }
    get size() { return this.#events.length }
    add(event) { this.#events.push(event); return this }
    *[Symbol.iterator]() { yield* this.#events }
    static from(text) { return new Day(new Date(text)) }
}

function sum() {
    let n = 0
    for (let i = 0; i < arguments.length; ++i)
        n += arguments[i]
    return n
}

function words(text) {
    const count = {}
    for (const word of text.toLowerCase().match(/[\p{L}']+/gu) ?? [])
        count[word] = (count[word] || 0) + 1
    const keys = Object.keys(count).sort((a, b) => count[b] - count[a] || (a < b ? -1 : 1))
    return keys.map(k => k.charAt(0).toUpperCase() + k.slice(1) + "=" + count[k]).join(", ")
}

function escape(text) {
    return text.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;" })[c]).replace(/\s{2,}/g, " ").replace("_", "-").replaceAll("--", "-")
}

function calendar(text) {
    const days = new Map(), seen = new Set()
    let event = null
    for (const line of text.replace(/\r?\n[ \t]/g, "").split(/\r?\n/)) {
        const at = line.indexOf(":")
        const [name, ...params] = line.substring(0, at).split(";")
        const value = line.substring(at + 1)
        switch (name) {
        case "BEGIN": event = { params }; break
        case "END":
            if (event && !seen.has(event.UID)) {
                seen.add(event.UID)
                const key = event.start.getFullYear() * 100 + event.start.getMonth()
                if (!days.has(key))
                    days.set(key, new Day(event.start))
                days.get(key).add(event)
            }
            event = null
            break
        case "DTSTART": {
            const m = /^(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)(Z?)$/.exec(value)
            if (m)
                event.start = m[7] ? new Date(Date.UTC(+m[1], m[2] - 1, +m[3], +m[4], +m[5])) : new Date(+m[1], m[2] - 1, +m[3], +m[4], +m[5])
            break
        }
        default: if (event) event[name] = value
        }
    }
    return days
}

function run(round) {
    const list = Array.from({ length: 40 }, (_, i) => ({ id: i, name: "n" + i % 7, at: (i * 37 + round) % 24, tags: i % 3 ? ["a", "b"] : null }))
    const groups = list.reduce((all, e) => { (all[e.name] ??= []).push(e); return all }, {})
    let text = ""
    for (const name in groups)
        text += name + ":" + groups[name].map(e => e.id).join("/") + ";"
    for (const [name, value] of Object.entries(groups))
        text += `${name}${value.length}`
    const flat = [].concat(...Object.values(groups)).flatMap(e => e.tags || []).concat(["c"], "d")
    const grid = new Array(12).fill(0).map((_, i) => new Array(4).fill(i))
    grid[3][2] += 5
    for (const e of list)
        grid[e.at >> 1][e.id & 3] = Math.max(grid[e.at >> 1][e.id & 3], e.id)
    list.splice(3, 5, { id: -1, name: "x", at: 1 })
    list.unshift(list.pop())
    list.reverse().sort((a, b) => a.at - b.at)
    const found = [list.find(e => e.at > 5), list.findIndex(e => e.id === 9), list.some(e => !e.tags), list.every(e => "id" in e), flat.includes("c"), flat.indexOf("d"), flat.lastIndexOf("a")]
    const copy = JSON.parse(JSON.stringify({ found, grid, when: new Date(0), nested: { a: [1.5, -0.25, 1e21, null, true], "k\n\u00e9": "\t\"q\"" } }, null, 2))
    delete copy.nested.a
    const when = new Date("2026-03-29T01:30:00+01:00"), day = new Date(2026, 2, 29)
    day.setHours(12, 30, 0, 0)
    day.setMonth(day.getMonth() + 1, 0)
    const zone = `${when.toISOString()} ${day.toLocaleDateString()} ${Date.parse("Mar 29, 2026 10:00")} ${day.getTimezoneOffset()} ${(day - when) / 86400000 | 0}`
    const url = decodeURIComponent(encodeURIComponent("/home/a b/ä.txt?q=1&r=%")) + encodeURI("file:///a b")
    const parts = "/usr/share/icons/some.icon.svg".split("/"), name = parts[parts.length - 1]
    const stem = name.substring(0, name.lastIndexOf(".")).padStart(12, "·").trim().padEnd(14)
    const { a = 1, ...others } = { b: 2, c: { d: [3, 4] } }
    const math = [Math.round(2.5), Math.hypot(3, 4), Math.pow(2, 0.5), Math.atan2(1, 2), Math.floor(-1.5), Math.min(...[3, 1, 2]), 7 % 3, -7 >> 1, (255).toString(16), (1234.5678).toFixed(2), Number("0x1f"), parseFloat("3.25px"), (0.1 + 0.2).toPrecision(3)]
    const slow = [5.5 % 2, -3 % 2.5, isFinite(round), Number.isInteger(3.5), isNaN("x"), Math.trunc(7.9), Math.sign(-3), 1 < "2", "a" < "b", null ?? 4]
    const filled = []
    for (let i = 0; i < 6; ++i)
        filled[i] = slow[(i * 7) % slow.length]
    const it = { from: 1, to: 4, [Symbol.iterator]() { let n = this.from; return { next: () => n <= this.to ? { value: n++, done: false } : { value: undefined, done: true } } } }
    let turns = 0
    for (const n of it)
        turns += n
    const symbols = [...new Set("mississippi")].map(c => c.codePointAt(0).toString(16)).join("")
    let caught = ""
    try { null.missing } catch (e) { caught = e.message + (e instanceof TypeError) } finally { caught += "." }
    try { JSON.parse("{") } catch (e) { caught += e.name }
    const big = [5, 3, 9, 1, 12, 40].sort(), weak = new WeakMap([[list, 1]])
    const days = calendar("BEGIN:VEVENT\r\nUID:1\r\nDTSTART;TZID=Europe/Berlin:20260329T100000\r\nSUMMARY:A long\r\n  title\r\nEND:VEVENT\nBEGIN:VEVENT\nUID:2\nDTSTART:20260401T083000Z\nEND:VEVENT\n")
    const total = [...days.values()].reduce((n, d) => n + [...d].length + d.size, 0)
    const bound = sum.bind(null, 1, 2), call = sum.apply(null, [1, 2, 3]) + sum.call(null, 4)
    Promise.resolve(total).then(n => n + 1).finally(() => {})
    return [text, zone, url, stem, a, others.c.d[1], math.join(), symbols, caught, big, weak.has(list), total, bound(3), call, words("The day the words' count, the end."), escape("a  <b> & \"c\"__"), copy.found.length, typeof copy, filled, turns].join(" | ")
}
