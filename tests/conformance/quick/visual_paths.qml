import QtQuick
import QtQuick.Shapes
Item {
    Shape {
        id: a
        ShapePath {
            id: p
            strokeWidth: -1
            PathRectangle { x: 10; y: 20; width: 70; height: 40; radius: 5; strokeAdjustment: 4 }
        }
    }
    Shape {
        id: b
        ShapePath {
            id: q
            strokeWidth: -1
            PathSvg { path: "M20,20h30v30h-30z" }
        }
    }
    Path {
        id: r
        PathPolyline { id: poly; path: [Qt.point(6,2),Qt.point(12,2),Qt.point(12,8)] }
    }
    Component.onCompleted: {
        console.log(p.closed,a.boundingRect.x,a.boundingRect.y,a.boundingRect.width,a.boundingRect.height)
        console.log(q.closed,b.boundingRect.x,b.boundingRect.y,b.boundingRect.width,b.boundingRect.height)
        console.log(poly.start.x,poly.start.y,poly.x,poly.y)
        console.log(r.closed,r.pointAtPercent(0).x,r.pointAtPercent(0.5).x,r.pointAtPercent(1).y)
        Qt.quit()
    }
}
