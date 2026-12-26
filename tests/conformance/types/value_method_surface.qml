import QtQuick

QtObject {
    Component.onCompleted: {
        const values=[Qt.vector2d(0,0),Qt.vector3d(0,0,0),Qt.vector4d(0,0,0,0),Qt.quaternion(1,0,0,0),Qt.matrix4x4(),Qt.rgba(1,0,0,1),Qt.point(0,0)]
        const names=["alpha","lighter","darker","tint","plus","minus","times","dotProduct","crossProduct","length","normalized","fuzzyEquals","toVector2d","toVector3d","toVector4d","translate","rotate","scale","lookAt","transposed","inverted","determinant","row","column","conjugated","isIdentity","setToIdentity","map","mapRect","rotatedVector","toEulerAngles","toQuaternion","toVector","inverse","rotateAround","fromAxisAndAngle","toAxisAndAngle"]
        for (let v of values) console.log(JSON.stringify([names.filter(k=>typeof v[k]==="function").join(",")]))
        Qt.quit()
    }
}
