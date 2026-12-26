import QtQuick

Item {
    Loader { id: holder; width: 80; height: 50; sourceComponent: Item { width: 33; height: 44 } }

    Component.onCompleted: {
        console.log(holder.width, holder.height, holder.item.width, holder.item.height)
        holder.width++
        console.log(holder.item.width)
        Qt.quit()
    }
}
