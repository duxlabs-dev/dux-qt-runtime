// The shapes of the functions that a desktop shell, a file manager and a calendar spend their time in.

const words = ("folder terminal calendar settings network browser music editor photos camera monitor weather system"
    + " player documents archive viewer screen volume battery bluetooth keyboard display power").split(" ")

function word(i) { return words[(i * 7919) % words.length] }

function agenda(count, many) {
    const calendars = []
    for (let i = 0; i < many; ++i)
        calendars.push({ id: "cal-" + i, name: "Calendar " + i, color: "#" + (i * 1118481 + 1052688).toString(16), owner: i % 2 ? "me@example.org" : "", off: i === 4 })
    const events = []
    for (let i = 0; i < count; ++i) {
        const at = new Date(2026, 11, 1 + i * 13 % 31, 8 + i % 11, i % 4 * 15)
        // Each eighth is an invitation that another calendar has too.
        const same = i % 8 === 7 ? events[i - 1] : null
        events.push({
            id: "event-" + i, uid: same ? same.uid : "uid-" + i, calendar: "cal-" + i % many, title: same ? same.title : word(i) + " " + word(i + 5),
            at: same ? same.at : at, to: same ? same.to : new Date(at.getTime() + (1 + i % 5) * 1800000), whole: same ? same.whole : i % 9 === 0,
            place: i % 3 ? "" : "Room " + i % 7, notes: "", status: i % 20 === 3 ? "off" : "on", fixed: i % 6 === 0,
            guests: i % 4 ? [] : [{ mail: "a@example.org", state: "yes" }, { mail: "me@example.org", me: true, state: "maybe" }]
        })
    }
    return { calendars: calendars, events: events }
}

let apps = [], files = [], blocks = [], tables = {}, reply = "", windows = []

function prepare() {
    apps = []
    for (let i = 0; i < 160; ++i)
        apps.push({ id: "org.example." + word(i) + i + ".desktop", name: word(i) + " " + word(i + 3), kind: i % 5 ? "app" : "setting", keywords: [word(i + 1), word(i + 2)], uses: i * 37 % 23 })
    files = []
    for (let i = 0; i < 300; ++i)
        files.push({ name: (i % 3 ? word(i) : word(i).toUpperCase()) + "-" + i * 31 % 300 + (i % 4 ? ".txt" : ""), size: i * 104729 % 9000000, time: 1.7e12 + i * 86399 % 7000 * 1e6, dir: i % 7 === 0 })
    blocks = []
    for (let i = 0; i < 40; ++i)
        blocks.push({ from: i * 7 % 20 / 2 + 8, hours: 0.5 + i % 4 * 0.5, column: 0, columns: 0 })
    tables = { plain: {}, context: {} }
    for (let i = 0; i < 400; ++i) {
        tables.plain["Open " + word(i) + " " + i] = "Öffne " + word(i) + " " + i
        tables.context["Close " + word(i) + " " + i] = { menu: "Schließe " + i, title: "Zu " + i }
    }
    windows = []
    for (let i = 0; i < 24; ++i)
        windows.push({ id: i, title: word(i) + " — " + i, app: word(i % 6), space: i % 4, focused: i === 9, x: i * 80 % 1920, width: 300 + i % 3 * 200 })
    reply = JSON.stringify({ result: { windows: windows, apps: apps.slice(0, 20), at: 1766700000, ok: true, none: null } })
}

const Weights = { exact: 1000, starts: 800, word: 500, within: 300, kind: { app: 100, setting: 80 } }
let ready = Object.create(null)

function prepared(item) {
    const name = String(item.name || "")
    let known = ready[name]
    if (known)
        return known
    const lower = name.toLowerCase()
    known = { lower: lower, words: lower.split(/[\s_-]+/) }
    ready[name] = known
    return known
}

function rate(item, query) {
    const text = prepared(item)
    let score = 0
    if (text.lower === query)
        score = Weights.exact
    else if (text.lower.startsWith(query))
        score = Weights.starts
    else if (text.words.some(w => w.startsWith(query)))
        score = Weights.word
    else if (text.lower.includes(query))
        score = Weights.within
    if (score === 0 && item.keywords) {
        for (var i = 0; i < item.keywords.length; i++) {
            if (item.keywords[i].toLowerCase().indexOf(query) >= 0) {
                score = Weights.within * 0.5
                break
            }
        }
    }
    return score === 0 ? 0 : score + (Weights.kind[item.kind] || 0) + Math.min(item.uses * 10, 200)
}

function tr(term, context) {
    const exact = tables.context[term]
    if (exact && context && exact[context])
        return exact[context]
    return tables.plain[term] || term
}

function pad(n) { return String(n).padStart(2, "0") }

function human(bytes) {
    const units = ["B", "KiB", "MiB", "GiB"]
    let at = 0
    while (bytes >= 1024 && at < units.length - 1) {
        bytes /= 1024
        ++at
    }
    return (at === 0 ? bytes : bytes.toFixed(1)) + " " + units[at]
}

var all = {
    // The launcher: what fits a query, best first.
    search: i => {
        const query = ["se", "browser", "e", "kb"][i % 4]
        const found = []
        for (let k = 0; k < apps.length; ++k) {
            const score = rate(apps[k], query)
            if (score > 0)
                found.push({ item: apps[k], score: score })
        }
        found.sort((a, b) => b.score - a.score || (a.item.name < b.item.name ? -1 : 1))
        return found.slice(0, 20).reduce((n, f) => n + f.score, 0)
    },
    // Blocks of a day side by side.
    layout: () => {
        const sorted = blocks.slice().sort((a, b) => a.from !== b.from ? a.from - b.from : b.hours - a.hours)
        let group = []
        let end = -1
        const ends = []
        const flush = () => {
            let columns = 0
            for (const b of group)
                columns = Math.max(columns, b.column + 1)
            for (const b of group)
                b.columns = columns
            group = []
            ends.length = 0
            end = -1
        }
        for (const b of sorted) {
            const to = b.from + b.hours
            if (group.length > 0 && b.from >= end)
                flush()
            let column = ends.findIndex(e => b.from >= e)
            if (column === -1) {
                column = ends.length
                ends.push(to)
            } else {
                ends[column] = to
            }
            b.column = column
            group.push(b)
            end = Math.max(end, to)
        }
        if (group.length > 0)
            flush()
        return sorted.reduce((n, b) => n + b.column * 10 + b.columns, 0)
    },
    // Short callbacks over arrays of records.
    callbacks: i => {
        const space = i % 4
        const here = windows.filter(w => w.space === space)
        const ids = here.map(w => w.id)
        const one = windows.find(w => w.focused)
        const busy = windows.some(w => w.space === space && w.width > 600) ? 1 : 0
        const all = here.every(w => w.width >= 300) ? 2 : 0
        let wide = 0
        windows.forEach(w => { wide += w.width })
        return ids.length + one.id + busy + all + wide + windows.findIndex(w => w.id === 20) + here.reduce((n, w) => n + w.x, 0)
    },
    // Times, sizes and labels.
    format: i => {
        let n = 0
        for (let k = 0; k < 12; ++k) {
            const minutes = (i * 7 + k * 53) % 1440
            const clock = `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`
            const label = words[k] + " (" + human(i * 1000 + k * 40961) + ", " + clock + ")"
            n += label.length + [words[k], clock, ""].filter(Boolean).join(" · ").length
        }
        return n
    },
    // Labels in another language, most of them found, with something put in.
    translate: i => {
        let n = 0
        for (let k = 0; k < 40; ++k) {
            const at = (i + k * 11) % 440
            n += tr("Open " + word(at) + " " + at, "").length + tr("Close " + word(at) + " " + at, "menu").length
        }
        return n + tr("%1 of %2 files", "").replace("%1", i % 9).replace("%2", "12").length
    },
    regexp: i => {
        const name = "org.example.Some_App-" + i % 50 + ".desktop"
        const plain = name.replace(/\.desktop$/, "").replace(/[_-]+/g, " ").replace(/([a-z])([A-Z])/g, "$1 $2")
        const html = "<b>Tom & \"Jerry\"</b> <i>5</i>".replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;")
        const url = /^(https?):\/\/([^\/:]+)(?::(\d+))?(\/.*)?$/.exec("https://example.org:8080/some/path?q=" + i % 10)
        const title = plain.replace(/\b\w/g, c => c.toUpperCase())
        return title.length + html.length + url[2].length + Number(url[3]) + (/^\s*#/.test(html) ? 1 : 0)
    },
    json: () => {
        const got = JSON.parse(reply)
        return got.result.windows.length + JSON.stringify(got.result.windows).length + JSON.stringify({ method: "focus", id: 7 }).length
    },
    // Copies of records with something changed.
    assign: i => {
        let n = 0
        for (let k = 0; k < 24; ++k) {
            const a = Object.assign({}, windows[k], { focused: k === i % 24 })
            const b = Object.assign({}, a, { title: "" })
            n += a.focused ? b.width : 1
        }
        const list = [...windows, windows[0]]
        return n + list.length + Object.keys(windows[0]).length
    },
    // A month's cells and the days between.
    dates: i => {
        const first = new Date(2026, i % 12, 1)
        const start = new Date(first)
        start.setDate(1 - (first.getDay() + 6) % 7)
        let n = 0
        for (let k = 0; k < 42; ++k) {
            const day = new Date(start.getFullYear(), start.getMonth(), start.getDate() + k)
            if (day.getMonth() === first.getMonth() && day >= first)
                n += day.getDate()
            day.setHours(12, 0, 0, 0)
            n += Math.round((day - first) / 86400000)
        }
        return n
    },
    hours: i => {
        const d = new Date(2026, 5, 1 + i % 28)
        let n = 0
        for (let k = 0; k < 24; ++k) {
            d.setHours(k, 30, 0, 0)
            n += d.getHours() + d.getMinutes()
        }
        return n
    },
    // Folders first, then by name or by size.
    sort: i => {
        const by = i % 3
        const list = files.slice()
        list.sort((a, b) => {
            if (a.dir !== b.dir)
                return a.dir ? -1 : 1
            if (by === 0)
                return a.size - b.size
            if (by === 1)
                return b.time - a.time
            const x = a.name.toLowerCase(), y = b.name.toLowerCase()
            return x < y ? -1 : x > y ? 1 : 0
        })
        return list[0].size + list[299].size
    },
    math: i => {
        let n = 0
        for (let k = 1; k < 100; ++k) {
            const x = k * 1.7 + i % 5
            n += Math.max(0, Math.min(1, x / 100)) + Math.floor(x) + Math.round(x * 2) + Math.abs(50 - x) + Math.ceil(x / 3)
            n += Math.sqrt(x) + Math.pow(x, 2) * 0.001 + Math.sin(x) + Math.max(x, k, 9)
        }
        return n
    },
    // Groups by a key, counts and sets.
    group: i => {
        const by = {}
        for (const f of files) {
            const dot = f.name.lastIndexOf(".")
            const kind = f.dir ? "folder" : dot < 0 ? "" : f.name.slice(dot + 1)
            if (!by[kind])
                by[kind] = []
            by[kind].push(f)
        }
        const seen = new Set()
        const count = new Map()
        for (const w of windows) {
            seen.add(w.app)
            count.set(w.app, (count.get(w.app) || 0) + 1)
        }
        let n = seen.size + count.get("folder") + i % 2
        for (const key of Object.keys(by))
            n += by[key].length * key.length
        for (const key in by)
            n += by[key][0].size
        return n
    },
    // Plain loops: a colour, a hash, a smoothed row of numbers.
    loops: i => {
        let hash = 5381
        const text = words[i % words.length] + words[(i + 1) % words.length]
        for (let k = 0; k < text.length; ++k)
            hash = (hash * 33 ^ text.charCodeAt(k)) >>> 0
        const row = []
        for (let k = 0; k < 64; ++k)
            row[k] = (hash >> k % 24 & 255) / 255
        let sum = 0
        for (let k = 1; k < 63; ++k)
            sum += (row[k - 1] + 2 * row[k] + row[k + 1]) / 4
        return sum
    }
}
