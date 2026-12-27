import QtQuick

QtObject {
    Component.onCompleted: {
        console.count("here")
        for (let i=0;i<2;++i) console.count("loop")
        console.assert(true, "ok")
        console.assert(false, "broken", 3)
        console.trace()
        console.exception("whoops")
        Qt.quit()
    }
}
