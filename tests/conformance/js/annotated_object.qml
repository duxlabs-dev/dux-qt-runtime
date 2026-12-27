import QtQuick

Item {
    function getName(obj: Item): string { return obj ? obj.objectName : "null" }
    Item { id: child; objectName: "kid" }

    Component.onCompleted: {
        console.log(getName(child), getName(null))
        try { console.log(getName({objectName: "plain"})) } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
