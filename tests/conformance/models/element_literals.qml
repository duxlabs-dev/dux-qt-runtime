import QtQuick

ListModel {
    id: model

    ListElement { a: 1; b: -2; c: "x"; d: `y`; e: true; f: Text.AlignRight; g: Qt.AlignLeft; h: qsTr("z"); i: null }

    Component.onCompleted: {
        const row = model.get(0);
        console.log(row.a, row.b, row.c, row.d, row.e, row.f, row.g, row.h, row.i);
        for (const value of ["1 + 2", "Math.PI", "[1]", "undefined", "Qt.point(1, 2)", "'a' + 'b'"]) {
            try {
                Qt.createQmlObject(`import QtQuick; ListModel { ListElement { a: ${value} } }`, model, "made");
                console.log(value, "is taken");
            } catch (e) {
                console.log(e.qmlErrors[0].message, e.qmlErrors[0].columnNumber);
            }
        }
        Qt.quit();
    }
}
