import QtQuick

Item {
    property var obj: null

    Component.onCompleted: {
        console.log(obj?.data?.n ?? 42)
        obj = {data: {n: 0}}
        console.log(obj?.data?.n ?? 42)
        Qt.quit()
    }
}
