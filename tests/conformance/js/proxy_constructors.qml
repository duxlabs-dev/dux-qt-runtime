import QtQml

QtObject {
    function attempt(f) {
        try {
            return f()
        } catch (e) {
            return e.name
        }
    }
    Component.onCompleted: {
        const revoked = Proxy.revocable([], {})
        revoked.revoke()
        const isArray = Array.isArray
        console.log(Array.isArray(new Proxy([], {})), Array.isArray(new Proxy({}, {})),
                    Array.isArray(new Proxy(new Proxy([], {}), {})), isArray(new Proxy([], {})),
                    attempt(() => Array.isArray(revoked.proxy)), [new Proxy([], {}), {}, []].map(Array.isArray))

        class A { constructor() { this.target = new.target } }
        class Derived extends (new Proxy(A, {})) {}
        const d = new Derived()
        console.log(d instanceof Derived, d instanceof A, d.target === Derived)

        const seen = []
        class Other {}
        const Trapped = new Proxy(A, {
            construct(target, args, newTarget) {
                const other = new Other()
                seen.push(other instanceof Other, other instanceof Trapping, newTarget === Trapping, newTarget === Trapped)
                return Reflect.construct(target, args, newTarget)
            }
        })
        class Trapping extends Trapped {}
        console.log(new Trapping() instanceof Trapping, seen)
        seen.length = 0
        console.log(new Trapped() instanceof A, seen)

        const Told = new Proxy(function () {}, {
            construct(target, args, newTarget) { return { same: newTarget === Told, args: args.length } }
        })
        console.log(JSON.stringify([new Told(1), Reflect.construct(Told, []), Reflect.construct(Told, [1, 2], A)]))
        const Plain = new Proxy(A, {})
        console.log(Reflect.construct(Plain, []).target === Plain, Reflect.construct(Plain, [], Other) instanceof Other)
        Qt.quit()
    }
}
