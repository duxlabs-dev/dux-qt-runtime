import QtQuick
Item {
    function t(n, f) { try { const v = f(); console.log(n, typeof v, String(v)) } catch (e) { console.log(n, "threw", e) } }
    Component.onCompleted: {
        // Neither a list nor a text, but for a font and what has a colour.
        t("rect", () => Qt.btoa(Qt.rect(0.5, 1, 1, 0.5)))
        t("point", () => Qt.btoa(Qt.point(1, 2)))
        t("size", () => Qt.btoa(Qt.size(1, 2)))
        t("vector2d", () => Qt.btoa(Qt.vector2d(1, 2)))
        t("vector3d", () => Qt.btoa(Qt.vector3d(1, 2, 3)))
        t("vector4d", () => Qt.btoa(Qt.vector4d(1, 2, 3, 4)))
        t("quaternion", () => Qt.btoa(Qt.quaternion(1, 2, 3, 4)))
        t("matrix", () => Qt.btoa(Qt.matrix4x4()))
        t("font", () => Qt.btoa(Qt.font({ family: "Google Sans Flex", pixelSize: 3 })))
        t("color", () => Qt.btoa(Qt.rgba(1, 0, 0, 1)))
        t("url", () => Qt.btoa(Qt.url("a:b")))
        t("atob rect", () => Qt.atob(Qt.rect(0.5, 1, 1, 0.5)))
        t("atob color", () => Qt.atob(Qt.rgba(1, 0, 0, 1)))
        // Cut short, or with what is no digit.
        for (const s of ["", "Q", "QU", "QUJ", "QUJD", "QUJDR", "QUJDRA", "QUJDRA==", "QUJDRB", "QU=JD", "Q U\nJ-D_", "====", "QUJD=Q"])
            t("atob " + JSON.stringify(s), () => JSON.stringify(Qt.atob(s)))
        for (const s of ["Q", "QU", "QUJDR", "QU=JD", "QUJDRB", "QUJDRA==", "QUJDRA=", "QUI=", "Q===", "====", "=", "QU=I", "QUJ=RA=="])
            t("atob list " + s, () => JSON.stringify(Array.from(new Uint8Array(Qt.atob(s.split(""))))))
        Qt.quit()
    }
}
