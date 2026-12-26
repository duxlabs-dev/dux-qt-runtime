# From an event to the picture

Each scene gets one of its `steps` and then draws a frame, 120 times a second and without a window. What counts is the CPU time of the whole process in between, so that nothing done on the side is missed.

    cargo run --release -p dux-conformance --example latency --features null-gpu -- [hover press key wheel drag] [--long]

`null-gpu` has Rune do all but the driver's part. Qt draws with its null RHI here, so only this compares. Without the feature the driver's part is included. Frames are drawn as a window has them, only where they differ from the one before; `--whole` draws all of each.

`Buttons.qml` has 96 buttons of QtQuick.Templates, for `hover` and `press`. `key` types into a TextField, `wheel` turns the wheel once a frame over a ListView of 100000 rows, `drag` moves an item with a DragHandler.

## Against Qt

With the null driver on both sides each scene took between a third and just over half of the CPU time of Qt 6.8.3 (basic render loop, offscreen, events sent through QTest; that program is not in the repository). More than half of ours is the renderer, and most of that is `Renderer::prepare`: it packs the glyphs again from the first box that changed to the end of the frame, and works out the bounds of its runs.
