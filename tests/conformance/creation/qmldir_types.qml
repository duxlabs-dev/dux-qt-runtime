import QtQuick
import "qmldir"

// What a folder's qmldir names, seen from the folder itself and from elsewhere.
Item {
    Inside {}
    Versioned { id: versioned }
    Other { id: other }
    NoVersion { id: free }
    Unlisted { id: unlisted }

    Component.onCompleted: {
        console.log(versioned.s, other.s, free.s, unlisted.s, Named.n, Lib.f(), Lib.k);
        const c = Qt.createComponent("qmldir/Inside.qml");
        console.log(c.status === Component.Ready, c.errorString());
        try {
            Qt.createQmlObject('import "qmldir"; Hidden {}', this);
        } catch (e) {
            console.log(e.qmlErrors[0].message);
        }
        Qt.quit();
    }
}
