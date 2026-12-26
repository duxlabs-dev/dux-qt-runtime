import QtQuick

Item {
    Loader { id: holder; sourceComponent: Item { width: 33; height: 44 } }

    Component.onCompleted: {
        console.log(holder.width, holder.height, holder.item.width, holder.item.height)
        holder.item.width = 72
        console.log(holder.width)
        Qt.quit()
    }
}
