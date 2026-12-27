import QtQuick

// Creates each file, waits, and prints the items in it.
Window {
    id: root

    property var files: []
    // What the runners of the conformance cases give it.
    property int seconds: 60
    // How long a file has before its items are printed.
    property int wait: 320
    property int at: 0
    property var last: null

    function r(n) {
        return typeof n === "number" ? Math.round(n * 100) / 100 : n;
    }

    function dump(o, path, left) {
        if (left.n-- < 0)
            return;
        let s = "ITEM " + path + " " + [r(o.x), r(o.y), r(o.width), r(o.height), r(o.implicitWidth), r(o.implicitHeight)].join(",");
        if (!o.visible)
            s += " hidden";
        if (o.opacity !== 1)
            s += " opacity " + r(o.opacity);
        if (!o.enabled)
            s += " disabled";
        if (o.activeFocus)
            s += " focus";
        if (typeof o.text === "string")
            s += " '" + o.text + "'";
        if (o.color !== undefined)
            s += " " + o.color;
        if (typeof o.radius === "number")
            s += " radius " + r(o.radius);
        console.log(s);
        let at = 0;
        const layers = [];
        for (const c of o.children) {
            // Qt has the source of a layer and its effect beside its item, where Rune needs none.
            const of = c.sourceItem;
            if (of && of.parent === o && of.layer.enabled) {
                layers.push(c);
                continue;
            }
            if (layers.some(l => c[l.sourceItem?.layer.samplerName ?? "source"] === l))
                continue;
            // An effect that doesn't declare the property for the source has it all the same, out of reach.
            if (c.fragmentShader && layers.some(l => c.x === l.sourceItem?.x && c.width === l.sourceItem.width && l.sourceItem.layer.effect))
                continue;
            dump(c, path + "." + at++, left);
        }
    }

    width: 1000
    height: 800
    visible: true

    Item {
        id: place
        width: 1000
        height: 800
    }

    Timer {
        id: next
        interval: 1
        running: true
        onTriggered: {
            if (root.last) {
                root.last.destroy();
                root.last = null;
            }
            if (root.at >= root.files.length) {
                console.log("END");
                Qt.quit();
                return;
            }
            const file = root.files[root.at++];
            console.log("FILE", file);
            const c = Qt.createComponent(file);
            if (c.status !== Component.Ready) {
                console.log("ERROR", c.errorString());
                next.restart();
                return;
            }
            root.last = c.createObject(place);
            look.restart();
        }
    }

    Timer {
        id: look
        interval: root.wait
        onTriggered: {
            // A window of the stubs has its items in one. A popup has none itself.
            const o = root.last && root.last.contentItem_ || root.last;
            if (o && o.children !== undefined && o.x !== undefined && o.closePolicy === undefined)
                root.dump(o, "", { n: 150 });
            next.restart();
        }
    }
}
