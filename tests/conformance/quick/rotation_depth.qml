import QtQuick

Item {
    id: root
    width: 400
    height: 300
    property bool done: false

    Item {
        id: card
        x: 30
        y: 20
        width: 200
        height: 100
        transform: Rotation {
            id: turn
            origin.x: 100
            origin.y: 50
            axis { x: 0; y: 1; z: 0 }
            angle: 32
        }
    }

    function report() {
        for (const p of [Qt.point(0,0), Qt.point(100,50), Qt.point(200,100)]) {
            const q = card.mapToItem(root, p)
            const back = root.mapToItem(card, q)
            console.log(Math.round(q.x*100), Math.round(q.y*100), Math.round(back.x), Math.round(back.y))
        }
    }
    Component.onCompleted: {
        report()
        console.log(root.childAt(42, 19) === card, root.childAt(215, 110) === card)
        card.scale = 0.9
        report()
        card.scale = 1
        turn.distanceToPlane = 250
        report()
        turn.axis = Qt.vector3d(1, 0, 0)
        report()
        turn.distanceToPlane = 0
        report()
        done = true
    }
}
