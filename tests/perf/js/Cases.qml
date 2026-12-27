import QtQuick
import "cases.js" as Cases

// What run.py has both runtimes do. `run` does a case `n` times and returns something that all of its work is in.
QtObject {
    id: root

    property var calendars: []
    property var events: []
    property bool merges: true
    readonly property var fallback: ["#89b4fa", "#a6e3a1"]

    function prepare() {
        const data = Cases.agenda(210, 6)
        calendars = data.calendars
        events = data.events
        Cases.prepare()
    }

    function run(name, n) {
        let sum = 0
        if (name === "events") {
            for (let i = 0; i < n; ++i)
                sum += onDay(new Date(2026, 11, 1 + i % 28)).length
        } else if (name === "agenda") {
            for (let i = 0; i < n; ++i)
                sum += upcoming().length
        } else {
            const f = Cases.all[name]
            for (let i = 0; i < n; ++i)
                sum += f(i)
        }
        return String(Math.round(sum * 1000) / 1000)
    }

    // A calendar's month: each cell asks for the events of its day.
    function calendar(id) {
        for (let i = 0; i < calendars.length; ++i) {
            if (calendars[i].id === id)
                return calendars[i]
        }
        return null
    }
    function off() {
        const ids = {}
        for (let i = 0; i < calendars.length; ++i) {
            if (calendars[i].off)
                ids[calendars[i].id] = true
        }
        return ids
    }
    function answer(entry) {
        const guests = entry.guests || []
        for (let i = 0; i < guests.length; ++i) {
            if (guests[i].me)
                return { state: guests[i].state, open: !entry.fixed }
        }
        return { state: "", open: false }
    }
    function dressed(entry) {
        const from = calendar(entry.calendar)
        const out = Object.assign({}, entry)
        out.color = from ? from.color : fallback[0]
        out.from = from ? from.name : ""
        out.owner = from ? (from.owner || from.id || "") : ""
        const mine = answer(out)
        out.state = mine.state
        out.open = mine.open
        return out
    }
    function within(from, to) {
        const skip = off()
        const out = []
        for (let i = 0; i < events.length; ++i) {
            const entry = events[i]
            if (skip[entry.calendar])
                continue
            if (entry.to <= from || entry.at >= to)
                continue
            out.push(dressed(entry))
        }
        out.sort((a, b) => a.whole !== b.whole ? (a.whole ? -1 : 1) : a.at - b.at)
        return joined(out)
    }
    function onDay(day) {
        const from = new Date(day.getFullYear(), day.getMonth(), day.getDate())
        const to = new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1)
        return within(from, to)
    }
    function names(entry) {
        const at = entry.at.getTime()
        const keys = ["t:" + entry.title + ":" + at + ":" + entry.to.getTime() + ":" + entry.whole]
        if (entry.uid)
            keys.unshift("u:" + entry.uid + ":" + at)
        return keys
    }
    function joined(list) {
        if (!merges)
            return list
        const groups = []
        const known = {}
        for (const entry of list) {
            const keys = names(entry)
            let group = null
            for (const key of keys) {
                const other = known[key]
                if (other && !other.seen[entry.calendar]) {
                    group = other
                    break
                }
            }
            if (!group) {
                group = { all: [], seen: {} }
                groups.push(group)
            }
            group.all.push(entry)
            group.seen[entry.calendar] = true
            for (const key of keys) {
                if (!known[key])
                    known[key] = group
            }
        }
        return groups.map(group => {
            if (group.all.length === 1)
                return group.all[0]
            const one = Object.assign({}, group.all[0])
            one.others = group.all.slice(1).map(other => ({ calendar: other.calendar, color: other.color }))
            return one
        })
    }
    // Its list of all that is to come.
    function upcoming() {
        const skip = off()
        return joined(events.filter(e => !skip[e.calendar] && e.status !== "off").map(e => dressed(e)).sort((a, b) => {
            const by = a.at.getTime() - b.at.getTime()
            if (by !== 0)
                return by
            return a.uid < b.uid ? -1 : a.uid > b.uid ? 1 : 0
        }))
    }
}
