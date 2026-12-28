pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io

// Settings kept in a file, and the colors that everything else reads.
Singleton {
    id: root
    property alias dark: saved.dark
    property alias recent: saved.recent
    readonly property color surface: dark ? "#141218" : "#fef7ff"
    readonly property color raised: Qt.tint(surface, Qt.rgba(accent.r, accent.g, accent.b, 0.12))
    readonly property color ink: dark ? "#e6e0e9" : "#1d1b20"
    readonly property color accent: Qt.color(saved.accent)
    readonly property int quick: 150
    readonly property string face: font.name
    readonly property string icons: signs.name

    function faded(color: color, by: real): color {
        return Qt.rgba(color.r, color.g, color.b, color.a * by)
    }

    FontLoader { id: font; source: "../../conformance/fonts/GoogleSansFlex-500.ttf" }
    FontLoader { id: signs; source: "Icons.ttf" }
    FileView {
        id: file
        path: Quickshell.dataPath("order.json")
        blockLoading: true
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onAdapterUpdated: writeAdapter()
        JsonAdapter {
            id: saved
            property bool dark: true
            property string accent: "#d0bcff"
            property var recent: []
        }
    }
}
