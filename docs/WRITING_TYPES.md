# Writing a QML type in Rust

`crates/dux-quick/src/item.rs` is the example. `crates/dux-engine/src/types.rs` documents the `class!` macro and the
hooks of `Native`.

- Declare it with `class!`. Slots and signals become constants: `item::WIDTH`, `area::CLICKED`. The order of the
  properties is the order `Object.keys` gives, so keep Qt's.
- Values live in the object's slots. The `state` struct holds only what isn't a property. It uses `Cell`s and
  `RefCell`s, and **never holds a borrow across a call that can reach QML**: `set`, `emit`, `announce`, `call`,
  creating or destroying objects. Clone what you need out of the borrow first.
- `obj.set(slot, v)` is a C++ setter: it leaves bindings alone, skips a `Behavior` and does nothing when the value
  is the same. `obj.set_together` changes several slots before anyone hears of it. `obj.assign` is an assignment in
  QML code. `obj.get` reads for native code, `obj.read` also records a dependency of the running binding.
- `filter` adjusts or refuses a value, `changed` reacts before the change signal goes out, `complete` is
  `componentComplete`, `leaving` runs while a dying object is still whole.
- For a filter that only matches specific native slots, declare `filters: MyState;` after `state` and use
  `dux_engine::filter_slots!` in the `Native` implementation, as in `Item`. Each arm contributes its slots even
  when it has a guard. Leave out the declaration if the filter needs to see other writes.
- `flag::COMPUTED` properties come from `read`. Call `obj.announce(slot)` when the result may have changed.
- `flag::FINAL` marks what Qt's metadata calls final: a document that declares the name again fails to load.
- Items draw through `item::Visual`: `paint` fills a display list, kept until `item::update(obj)`. Moving, stacking
  and visibility are handled by `Item`.
- To follow another item use `item::watch`, not its signals: watchers hear before QML does, as Qt's do.
- Make objects from a `Component` with `Recipe` and `Making`: `start`, `init` for initial properties, `finish`.
  Names a delegate sees (`index`, `modelData`, roles) are properties of the `extra` object given to `start`.
- Timers and later work go through `Engine::after` and `Engine::later`.
- An unsupported property or value is an error or a warning, never silently ignored.
- What a type is to assistive technology without an `Accessible` of its own is an `access::Nature`, set with
  `access::set_nature`. Its functions read with `obj.read`: the node follows what they read.
- Register the type in a `register(e)` function of its module, called from the crate's `register`.

## A first type

Create the examples directory if necessary and put this in `crates/dux-qt-runtime/examples/counter.rs`.
The runtime registers the type on every reload.

```rust
use dux_engine::{Engine, Value, class};
use dux_qt_runtime::App;

class! {
    COUNTER "Counter": dux_engine::builtin::QT_OBJECT, mod counter {
        props {
            COUNT "count": Ty::Int;
        }
        methods {
            "increment" => |o, _| {
                o.set(counter::COUNT, o.num(counter::COUNT) + 1.);
                Ok(Value::Undefined)
            };
        }
    }
}

fn register(e: &Engine) {
    e.register("Example", &[], &[("Counter", &COUNTER)]);
}

fn main() {
    std::process::exit(App::new().register(register).run("shell.qml"));
}
```

Save this as `shell.qml` in a clean workspace root and run
`cargo run -p dux-qt-runtime --example counter`. It prints 42 and exits.

```qml
import QtQml
import Example

Counter {
    count: 41
    Component.onCompleted: {
        increment()
        console.log(count)
        Qt.quit()
    }
}
```

A `Sandbox` starts your program again for each worker, with arguments that the
runtime knows. Call `run` before you look at the arguments or start threads.

For a built-in type, put the declaration in the crate that owns its module and
call its registration from that crate's `register` function.

## Tests

`cargo run -p dux-conformance -- quick/anchor_center_bottom quick/focus_` runs selected cases
and shows transcript differences. [Recording instructions](../tests/conformance/README.md)
explain how to add a case with real Qt. Check the case fails before fixing the bug and run
`cargo xtask conformance` after the change. The accepted differences are in
[`known.txt`](../tests/conformance/known.txt).
