# Incubation order

Run each file with `dux-qt-runtime --no-color -p "$PWD/order.qml"`
(substitute the file name). The fixtures contain the trimmed text after
`TRACE` on Qt 6.8.3, recorded with a headless Sway output. The Rust test
`loader_turns` drives the same bodies with explicit event and frame turns.
These use the shell controller. A plain engine without an incubation
controller can complete asynchronous requests synchronously.

* In dux-qt-runtime, core/reload.cpp defers initial activation until reload
  and schedules a later reload for dynamically created objects. In
  core/lazyloader.cpp, loading changes before creation can start. The
  activeAsync getter reflects the published item. Reading item while
  incubating forces completion. Setting active false during a loading-only
  request leaves that request intact. Setting activeAsync false cancels it.
* core/incubator.cpp schedules bounded slices between frames and from
  the event loop. Work started from a frame can run before the next batch
  of posted calls. In the timer case the posted call and zero timer run
  first. An uninterrupted small component can finish within a slice,
  including publication in the same turn as its completion handlers.
  Pending calls run between slices of a larger component.
* Qt documents [the incubation modes and nested completion](https://doc.qt.io/qt-6/qqmlincubator.html)
  and [the controller's role](https://doc.qt.io/qt-6/qqmlincubationcontroller.html).
  The traces pin down scheduling for this controller and these inputs.
