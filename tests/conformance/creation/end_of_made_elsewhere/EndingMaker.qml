import QtQuick

Item {
    id: maker
    required property var con
    property alias part: part
    property alias deep: deep
    Component.onDestruction: console.log(" maker ends", con?.host)
    Component {
        id: part
        Item {
            id: made
            property string name
            property string seen: con.host + maker.con.host
            onSeenChanged: console.log(" ", name, "sees", seen)
            Component.onDestruction: console.log(" ", name, "ends", con.host, maker.con.host, seen)
            Item { Component.onDestruction: console.log(" ", made.name, "child ends", con.host) }
        }
    }
    Component {
        id: deep
        Item {
            id: outer
            property Component inner: Component { Item { Component.onDestruction: console.log("  inner ends", con.host, outer.n) } }
            property int n: 4
            Component.onDestruction: console.log("  outer ends", con.host)
        }
    }
}
