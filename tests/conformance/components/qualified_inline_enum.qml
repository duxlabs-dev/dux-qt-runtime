import QtQuick
import "qualified_inline_enum"

Item {
    Holder { id: holder }
    Holder.Badge { id: badge }
    Component.onCompleted: {
        try { console.log(Holder.Badge.Off) } catch (e) { console.log(String(e)) }
        console.log(badge.code)
        Qt.quit()
    }
}
