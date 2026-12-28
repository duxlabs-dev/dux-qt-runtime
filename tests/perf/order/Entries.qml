pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// What a program reads at its start and as files change: a folder's entries, times and names.
Singleton {
    id: root
    property var all: []
    property string search
    property var chosen: ({})
    readonly property var shown: all.filter(e => matches(e)).sort((a, b) => b.folder - a.folder || a.name.localeCompare(b.name))
    readonly property var days: new Map(all.map(e => [e.time.toDateString(), e]))
    signal read(int count)

    function matches(entry): bool {
        const words = search.toLowerCase().split(/\s+/).filter(Boolean)
        if (words.length === 1 && /^[a-z]$/.test(words[0]))
            return new RegExp("\\b" + words[0], "i").test(entry.name)
        return words.every(word => entry.name.toLowerCase().includes(word))
    }

    function size(bytes: real): string {
        const units = ["B", "KB", "MB", "GB"]
        let i = 0
        while (bytes >= 1024 && i < units.length - 1) {
            bytes /= 1024
            ++i
        }
        return `${bytes.toFixed(i ? 1 : 0)} ${units[i]}`
    }

    function parse(text) {
        const kinds = { md: "Text", rs: "Code", qml: "Code", png: "Picture", svg: "Drawing" }
        const line = /^(\d+) (\d+)\.\d+ ([a-z]) (.*)$/
        const list = []
        for (const row of text.trim().split("\n")) {
            const [, bytes, seconds, type, name] = line.exec(row) ?? []
            if (!name)
                continue
            const { groups } = name.match(/^(?<stem>.+?)(?:\.(?<suffix>[^.]+))?$/)
            const time = new Date(Number(seconds) * 1000)
            list.push({ name, stem: groups.stem, folder: type === "d", kind: kinds[groups.suffix] ?? "File",
                        bytes: parseInt(bytes, 10), time, ...(type === "l" && { link: true }) })
        }
        return list
    }

    function toggle(name) {
        const next = Object.assign({}, chosen)
        if (!delete next[name] || !chosen[name])
            next[name] = true
        chosen = next
    }

    Process {
        running: true
        command: ["sh", "-c", "for i in 1 2 3 4 5 6 7 8; do for n in notes.md 'main file.rs' Page.qml picture.png drawing.svg Folder README archive.tar.gz; do echo \"$((i * 7919)) $((1700000000 + i * 86399)).5 $([ \"$n\" = Folder ] && echo d || echo f) $i $n\"; done; done; echo done >&2"]
        stdout: StdioCollector { onStreamFinished: { root.all = root.parse(text); root.read(root.all.length) } }
        stderr: SplitParser { onRead: line => console.debug(line) }
        onExited: code => { if (code) console.warn("Listing failed", code) }
    }
}
