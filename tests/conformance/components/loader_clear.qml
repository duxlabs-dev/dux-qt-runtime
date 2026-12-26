import QtQuick

Item {
    Loader { id: holder; sourceComponent: Item { width: 12 } }

    Component.onCompleted: {
        console.log(holder.status, holder.width)
        holder.sourceComponent = null
        console.log(holder.status, holder.item, holder.width)
        Qt.quit()
    }
}
