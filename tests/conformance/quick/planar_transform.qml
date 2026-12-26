import QtQuick

Item {
    property bool done: false

    Component.onCompleted: {
        console.log(PlanarTransform.identity());
        console.log(PlanarTransform.fromAffineMatrix(1, 2, 3, 4, 5, 6));
        console.log(PlanarTransform.fromTranslate(3, 4));
        console.log(PlanarTransform.fromScale(2, 3));
        console.log(PlanarTransform.fromScale(2, 3, 10, 20));
        console.log(PlanarTransform.fromRotate(90));
        console.log(PlanarTransform.fromShear(0.5, 0.25));
        console.log(PlanarTransform.fromShear(0.5, 0.25, 10, 20));
        try {
            PlanarTransform.fromTranslate();
        } catch (e) {
            console.log(e);
        }
        done = true;
    }
}
