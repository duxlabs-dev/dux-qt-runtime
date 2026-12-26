import QtQuick
import "bound_url"
Item {
    Icon { id: icon }
    Component.onCompleted: {
        console.log(icon.pack, icon.file)
        icon.name = "next"
        console.log(icon.file)
        Qt.quit()
    }
}
