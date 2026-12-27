import QtQml

QtObject {
    function made(f) {
        try {
            const list = f()
            return Object.prototype.toString.call(list) + " " + Array.from(list)
        } catch (e) {
            return e.name
        }
    }
    Component.onCompleted: {
        const TypedArray = Object.getPrototypeOf(Uint8Array)
        class Mine extends Float32Array {}
        class Further extends Mine {}
        for (const maker of [{}, Array, Object, undefined, () => 1, TypedArray, Uint8Array, Float32Array, Mine, Further])
            console.log(made(() => TypedArray.from.call(maker, [1.5, 2])), "/", made(() => TypedArray.of.call(maker, 1.5, 2)))
        console.log(made(() => Mine.from([1.5])), "/", made(() => Mine.of(1.5)), "/", made(() => Int16Array.from([1.5])))
        Qt.quit()
    }
}
