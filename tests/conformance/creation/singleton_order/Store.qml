pragma Singleton
import QtQuick
QtObject {
    property int amount: { console.log("init"); return 3 }
    Component.onCompleted: console.log("singleton complete")
    Component.onDestruction: console.log("singleton destroy")
}
