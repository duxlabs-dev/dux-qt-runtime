import QtQuick

Item {
    Component.onCompleted: {
        function* gen() { yield 2; yield 5; return 9 }
        let it = gen()
        for (let i=0; i<4; ++i) {
            let v = it.next()
            console.log(v.value, v.done)
        }
        Qt.quit()
    }
}
