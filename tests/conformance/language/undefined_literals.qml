import QtQuick

// `undefined` resets what can be reset. For the rest it is no error, but a binding that gives nothing.
Item {
    id: top
    width: undefined
    opacity: undefined
    enabled: undefined
    parent: undefined
    anchors.fill: undefined
    anchors.margins: undefined
    z: undefined
    state: undefined
    property int whole: undefined
    property real number: undefined
    property bool flag: undefined
    property string text: undefined
    property url address: undefined
    property color tint: undefined
    property date day: undefined
    property point at: undefined
    property size extent: undefined
    property rect area: undefined
    property var any: undefined
    property Item item: undefined
    property QtObject object: undefined
    property Component component: undefined
    property list<int> numbers: undefined
    property list<string> names: undefined
    property list<QtObject> objects: undefined
    // Only properties of the document's own take null for these.
    property color none: null
    Rectangle { id: box; border.width: undefined; border.color: undefined; radius: undefined; gradient: undefined }
    Text { id: label; text: undefined; font.pixelSize: undefined; font.family: "Demo"; wrapMode: undefined; elide: undefined }
    Timer { id: timer; interval: undefined; running: undefined }
    MouseArea { id: mouse; cursorShape: undefined; acceptedButtons: undefined }
    Component.onCompleted: {
        console.log(width, opacity, enabled, z, whole, number, flag, JSON.stringify(text), address.toString() === "")
        console.log(tint, day, at, extent, area, any, item, object, component, numbers.length, names.length, objects.length)
        console.log(none, box.border.width, box.radius, label.wrapMode, label.elide, timer.interval, timer.running)
        const made = source => {
            try {
                const o = Qt.createQmlObject("import QtQuick\nRectangle { " + source + " }", top)
                console.log(source, "|", o.p)
            } catch (e) {
                console.log(source, "|", e.qmlErrors.map(e => e.lineNumber + ":" + e.columnNumber + " " + e.message))
            }
        }
        made("color: null")
        made("property color p: null")
        made("property list<color> p: null")
        made("property list<int> p: 5")
        made("property list<var> p: null")
        made("property date p: null")
        made("property int p: null")
        Qt.quit()
    }
}
