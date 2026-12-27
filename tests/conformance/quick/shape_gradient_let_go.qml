import QtQuick
import QtQuick.Shapes

Shape {
    LinearGradient { id: first; GradientStop { id: a; color: "red" } }
    LinearGradient { id: second; GradientStop { id: b; color: "blue" } }
    ShapePath {
        id: path
        property int told: 0
        onShapePathChanged: ++told
    }

    function stops(text) {
        path.told = 0
        a.color = Qt.darker(a.color)
        const one = path.told
        b.color = Qt.darker(b.color)
        console.log(text, one, path.told - one)
    }

    Component.onCompleted: {
        for (const name of ["fillGradient", "strokeGradient"]) {
            path[name] = first
            stops("first")
            path[name] = second
            stops("second")
            path[name] = first
            path[name] = second
            path[name] = first
            stops("back")
            path[name] = null
            stops("none")
        }
        path.fillGradient = first
        path.strokeGradient = first
        stops("both")
        path.strokeGradient = null
        stops("fill alone")
        Qt.quit()
    }
}
