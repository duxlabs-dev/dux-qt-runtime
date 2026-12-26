import QtQuick

// A property and a signal read a date from a text, a parameter and a return value don't.
Item {
    id: root
    property date d
    signal told(date d)
    onTold: d => console.log("told", +d)
    function given(x: date): real { return +x }
    function made(x: string): date { return x }
    Component.onCompleted: {
        for (const t of ["2024-03-01T12:30:00.000Z", "2024-03-01T12:30:00Z"]) {
            d = t
            root.told(t)
            console.log(t, +d, given(t), +made(t))
        }
        console.log(given(new Date(7)), given(null))
        Qt.quit()
    }
}
