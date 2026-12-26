import QtQuick

Item {
    property string value

    Component.onCompleted: {
        for (let x of [0, -0, 1.8, -2.8, 2147483648, 4294967297, 1e100, NaN, Infinity, -Infinity, null, true, false, "", "0", "false", "23", "x"]) {
            try { value = x; console.log(typeof x, x, "=>", typeof value, JSON.stringify(value), "[" + String(value) + "]") }
            catch (e) { console.log(typeof x, x, String(e)) }
        }
        Qt.quit()
    }
}
