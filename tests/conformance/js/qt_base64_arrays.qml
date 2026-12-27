import QtQuick
Item {
    id: root
    function t(n, f) { try { const x = f(); console.log(n, typeof x, x instanceof ArrayBuffer, String(x), x.byteLength) } catch (e) { console.log(n, String(e)) } }
    Component.onCompleted: {
        for (const v of [[], ["Y", "Q", "=", "="], [89, 81, 61, 61], ["Y", "Q"], ["YQ=="], ["Y", 81], ["\u0100"], [" "], ["!"], [256], [255], [2.5], [""], [null], [true], [-0], ["1"], [1]]) {
            t("atob " + JSON.stringify(v), () => Qt.atob(v))
            t("btoa " + JSON.stringify(v), () => Qt.btoa(v))
        }
        const none = new ArrayBuffer(0)
        t("btoa none", () => Qt.btoa(none))
        t("atob none", () => Qt.atob(none))
        t("btoa buffer", () => Qt.btoa(new Uint8Array([97, 0, 255]).buffer))
        t("atob buffer", () => Qt.atob(new Uint8Array([89, 81, 61, 61]).buffer))
        t("btoa view", () => Qt.btoa(new Uint8Array([97, 0, 255])))
        t("btoa object", () => Qt.btoa({ length: 2, 0: 97, 1: 98 }))
        t("btoa sparse", () => Qt.btoa([, 97]))
        Qt.quit()
    }
}
