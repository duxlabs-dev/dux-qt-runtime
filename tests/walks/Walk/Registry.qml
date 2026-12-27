pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

Singleton {
    id: root
    property var probes: []
    function add(p) { probes = probes.concat([p]); }
    function remove(p) { probes = probes.filter(x => x !== p); }
    function n(v) { return Math.round(v * 10) / 10; }
    function rect(item) {
        const p = item.mapToItem(null, 0, 0), q = item.mapToItem(null, item.width, item.height);
        return [Math.min(p.x, q.x), Math.min(p.y, q.y), Math.max(p.x, q.x), Math.max(p.y, q.y)];
    }
    function cut(a, b) { return [Math.max(a[0], b[0]), Math.max(a[1], b[1]), Math.min(a[2], b[2]), Math.min(a[3], b[3])]; }
    function box(r) { return [n(r[0]), n(r[1]), n(r[2] - r[0]), n(r[3] - r[1])]; }
    function name(item) { return String(item).replace(/(_QMLTYPE_\d+|_QML_\d+|\().*/, ""); }
    function field(item) {
        return { text: item.text, cursor: item.cursorPosition, sel: item.selectedText, pre: item.preeditText ?? "" };
    }
    function record(item, r, opacity) {
        const base = { box: box(r) };
        if (opacity < 0.995) base.opacity = n(opacity);
        if (item instanceof Text) {
            if (!item.text) return null;
            return Object.assign(base, { kind: "text", text: item.text, color: String(item.color), size: item.font.pixelSize, cut: item.truncated });
        }
        if (item instanceof TextInput || item instanceof TextEdit)
            return Object.assign(base, { kind: "field", color: String(item.color), focus: item.activeFocus }, field(item));
        if (item instanceof Rectangle) {
            const border = item.border.width > 0 && item.border.color.a > 0 ? String(item.border.color) + "/" + item.border.width : "";
            if (item.color.a === 0 && !border) return null;
            return Object.assign(base, { kind: "rect", color: String(item.color), radius: n(item.radius), border: border });
        }
        if (item instanceof Image)
            return item.source == "" ? null : Object.assign(base, { kind: "image", text: String(item.source).split("/").pop().slice(0, 60), color: "", status: item.status });
        if (item instanceof Flickable)
            return Object.assign(base, { kind: "flick", at: [n(item.contentX), n(item.contentY)], size: [n(item.contentWidth), n(item.contentHeight)] });
        return null;
    }
    function walk(item, clip, opacity, out) {
        if (!item.visible) return;
        opacity *= item.opacity;
        if (opacity < 0.01) return;
        const whole = rect(item);
        const seen = cut(whole, clip);
        const shown = seen[2] - seen[0] > 0.01 && seen[3] - seen[1] > 0.01;
        if (shown) {
            const r = record(item, whole, opacity);
            if (r) out.push(r);
        }
        if (item.clip) {
            if (!shown) return;
            clip = seen;
        }
        for (const child of item.children) walk(child, clip, opacity, out);
    }
    function focusOf(item) {
        if (!item) return null;
        const chain = [];
        for (let i = item; i && chain.length < 4; i = i.parent) chain.push(name(i));
        const f = { box: box(rect(item)), chain: chain, vis: item.visible };
        if (item instanceof TextInput || item instanceof TextEdit) Object.assign(f, field(item));
        return f;
    }
    function dump() {
        const windows = [];
        for (const p of probes) {
            let top = p;
            while (top.parent) top = top.parent;
            if (!p.win || !p.win.visible) continue;
            const items = [];
            walk(top, [0, 0, top.width, top.height], 1, items);
            // A bounded layer is anchored to the top left of its output.
            // Wayland mapToGlobal can still give coordinates local to the layer.
            const layerOrigin = p.shell?.bounded && p.shell.renderBounds && p.shell.screen
                ? [p.shell.screen.x + p.shell.renderBounds.x, p.shell.screen.y + p.shell.renderBounds.y] : undefined;
            // Qt can miss the transient child notification when its parent loses activation.
            windows.push({ layerOrigin, where: p.where, title: p.win.title ?? "", size: [top.width, top.height], active: p.win.active, global: (q => [n(q.x), n(q.y)])(top.mapToGlobal(0, 0)), focus: focusOf(p.focusItem), items: items });
        }
        return windows;
    }
    SocketServer {
        active: true
        path: Quickshell.env("WALK_SOCKET")
        handler: Socket {
            id: link
            parser: SplitParser {
                onRead: line => {
                    let answer;
                    try {
                        switch (line) {
                        case "dump": answer = dump(); break;
                        case "1": answer = 1; break;
                        case "visible": answer = probes.filter(p => p.win && p.win.visible).map(p => p.where).sort(); break;
                        case "trayOpen": answer = probes.some(p => p.where.startsWith("TrayMenuPopout:") && p.parent.shouldBeVisible); break;
                        case "month": answer = probes.find(p => p.where.startsWith("CalendarWindow:")).shell.displayDate.getMonth(); break;
                        case "tabs": answer = probes.find(p => p.where.startsWith("MainWindow:") && p.win && p.win.visible).shell.tabManager.tabs.length; break;
                        case "panes":
                            answer = probes.filter(p => p.where.startsWith("MainWindow:") && p.win && p.win.visible)
                                .map(p => p.shell.panes.slice(0, p.shell.splitView ? 2 : 1).map(pane => pane.path));
                            break;
                        default: answer = Function("probes", "return " + line)(probes);
                        }
                    } catch (e) { answer = { error: String(e), stack: e.stack }; }
                    link.write(JSON.stringify(answer ?? null) + "\n");
                    link.flush();
                }
            }
        }
    }
}
