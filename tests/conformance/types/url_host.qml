import QtQuick

// The host of a url is in small letters, the rest stays.
QtObject {
    property url u
    property url early: "Image://Theme/Icon"
    Component.onCompleted: {
        console.log(early)
        for (const s of ["HTTP://EXAMPLE.ORG/X?Y=1#Z", "http://User:Pw@EXAMPLE.org:8080/A", "http://Ex\u00c4mple.org/\u00c4", "http://[::AB]/X", "file://Server/Home/X", "FILE:///Home/X", "qrc:/Main.QML", "image://Icon", "data:Image/PNG,AB", "mailto:Me@EXAMPLE.org", "http://A.B?Q=A", "http://A.B#F", "//HOST/x", "Rel/Path"]) {
            u = s
            console.log(s, u, String(Qt.url(s)))
        }
        console.log(typeof Qt.url("http://A.B/C").valueOf(), Qt.url("http://A.B/C").valueOf())
        Qt.quit()
    }
}
