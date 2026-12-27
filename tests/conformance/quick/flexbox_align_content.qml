import QtQuick
import QtQuick.Layouts
Item {
    FlexboxLayout {
        id: box
        width: 200; height: 100
        Item { id: first; implicitWidth: 30; implicitHeight: 20 }
        Item { implicitWidth: 30; implicitHeight: 10 }
    }
    Component.onCompleted: {
        const contents = { Start: FlexboxLayout.AlignStart, Center: FlexboxLayout.AlignCenter, End: FlexboxLayout.AlignEnd,
            Stretch: FlexboxLayout.AlignStretch, Between: FlexboxLayout.AlignSpaceBetween, Around: FlexboxLayout.AlignSpaceAround }
        const items = { Start: FlexboxLayout.AlignStart, End: FlexboxLayout.AlignEnd }
        for (const wrap of [FlexboxLayout.NoWrap, FlexboxLayout.Wrap]) {
            for (const content in contents) {
                for (const item in items) {
                    box.wrap = wrap
                    box.alignContent = contents[content]
                    box.alignItems = items[item]
                    box.ensurePolished()
                    console.log(wrap == FlexboxLayout.Wrap, content, item, first.y, first.height)
                }
            }
        }
        Qt.quit()
    }
}
