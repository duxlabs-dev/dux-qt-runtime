import QtQuick
import QtQml.Models
Item { width: 200; height: 100
    DelegateModel { id: dm; model: 3
        delegate: Package {
            Item { Package.name: "grid"; property string t: "g" + index; Component.onDestruction: console.log("gone", t) }
            Item { Package.name: "list"; property string t: "l" + index; Component.onDestruction: console.log("gone", t) } } }
Column { Repeater { model: dm.parts.grid } }
Column { Repeater { model: dm.parts.list } }
Timer { interval: 50; running: true; onTriggered: { dm.model = 0; console.log("zero"); Qt.callLater(() => { console.log("later"); Qt.quit() }) } }
}
