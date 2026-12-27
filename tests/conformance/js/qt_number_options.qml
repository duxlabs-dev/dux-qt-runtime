import QtQuick

QtObject {
    Component.onCompleted: {
        let l = Qt.locale("en_US")
        console.log(l.numberOptions,Locale.OmitGroupSeparator,Locale.RejectGroupSeparator)
        l.numberOptions = Locale.OmitGroupSeparator
        console.log((12345.6).toLocaleString(l,"f",1))
        for (let s of ["bad", "1,23", "12,345.6", ""]) {
            try { console.log(Number.fromLocaleString(l,s)) } catch (e) { console.log(String(e)) }
        }
        Qt.quit()
    }
}
