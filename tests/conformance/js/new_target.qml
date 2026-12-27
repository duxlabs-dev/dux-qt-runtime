import QtQuick

Item {
    function name(target) { return target ? target.name : String(target) }

    function classes() {
        class A { constructor() { this.target = new.target } }
        class B extends A {}
        class C extends B { constructor() { super(); this.own = new.target } }
        const c = new C()
        console.log(name(new A().target), name(new B().target), name(c.target), name(c.own))
    }

    function abstractClass() {
        class Shape {
            constructor() {
                if (new.target === Shape)
                    throw new TypeError("Shape is abstract")
            }
        }
        class Circle extends Shape {}
        try {
            new Shape()
        } catch (e) {
            console.log(e.message)
        }
        console.log(new Circle() instanceof Shape)
    }

    function arrows() {
        function F() { this.target = (() => (() => new.target)())() }
        class A { constructor() { this.read = () => new.target } }
        class B extends A { constructor() { super(); this.own = () => new.target } }
        const b = new B()
        new A()
        console.log(name(new F().target), name(new A().read()), name(b.read()), name(b.own()))
        console.log(name((function() { return (() => new.target)() })()))
    }

    function reflected() {
        function F() { this.target = new.target }
        class A { constructor() { this.target = new.target } }
        const f = Reflect.construct(F, [], A), a = Reflect.construct(A, [], F)
        console.log(name(f.target), f instanceof A, name(a.target), a instanceof F)
    }

    function functionParent() {
        function F() { this.target = new.target }
        class A extends F {}
        console.log(name(new F().target), name(new A().target))
    }

    function calls() {
        function plain() { return new.target }
        function F(first = new.target) {
            this.first = first
            this.called = plain()
            this.method = { read() { return new.target } }.read()
            this.mapped = [1].map(plain)[0]
            this.after = new.target
        }
        const f = new F()
        console.log(name(f.first), f.called, f.method, f.mapped, name(f.after), plain())
    }

    function manyArguments() {
        function F(a) { this.values = [a, arguments.length, name(new.target)] }
        function G(...rest) { this.values = [rest.length, name(new.target)] }
        console.log(new F(1, 2, 3).values, new F().values, new G(1, 2).values)
    }

    Component.onCompleted: {
        classes()
        abstractClass()
        arrows()
        reflected()
        functionParent()
        calls()
        manyArguments()
        Qt.quit()
    }
}
