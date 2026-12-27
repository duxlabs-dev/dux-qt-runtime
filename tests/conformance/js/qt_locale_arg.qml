import QtQuick

QtObject {
    Component.onCompleted: {
        for (let n of [42,0,-0,12.3456789,1234567,true,false,null]) {
            try { console.log("%1 %L1 %2".arg(n)) } catch(e) { console.log(String(e)) }
        }
        console.log("%1 %3 %2 %3".arg("one").arg("two").arg("three"))
        Qt.quit()
    }
}
