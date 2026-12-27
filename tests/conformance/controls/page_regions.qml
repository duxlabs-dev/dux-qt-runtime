import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Page {
        id: page; width: 200; height: 140; padding: 4; spacing: 3
        header: Item { height: 20 }
        footer: Item { height: 10 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(page.header.y, page.header.width, page.footer.y, page.footer.width)
            console.log(page.contentItem.x, page.contentItem.y, page.contentItem.width, page.contentItem.height)
            Qt.quit()
        }
    }
}
