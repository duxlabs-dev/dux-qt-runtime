import QtQuick
Window {
    visible: true
    width: 20; height: 20
    Canvas {
        width: 20; height: 20
        contextType: "2d"
        onPaint: function(region) {
            let c = context
            function pixel(x, y) {
                let d = c.getImageData(x, y, 1, 1).data
                return [d[0], d[1], d[2], d[3]].join(",")
            }
            console.log(available, region.x, region.y, region.width, region.height)
            console.log(canvasSize.width, tileSize.height, canvasWindow.width, renderStrategy, renderTarget)
            console.log(getContext("2d") === c, c.fillRect(0,0,1,1) === c)
            console.log(pixel(0,0), pixel(19,19))
            c.fillStyle = "rgba(255,0,0,0.5)"
            c.fillRect(2,2,4,4)
            console.log(pixel(2,2), pixel(6,6))
            c.globalAlpha = 0.5
            c.fillStyle = "blue"
            c.fillRect(8,8,2,2)
            console.log(pixel(8,8))
            c.clearRect(2,2,1,1)
            console.log(pixel(2,2), pixel(3,3))
            console.log(toDataURL().slice(0,30))
            // Of a shape that is beside the canvas.
            c.globalAlpha = 1
            c.shadowColor = "lime"
            c.shadowOffsetX = 25
            c.fillRect(-15,12,4,4)
            console.log(pixel(11,13), pixel(5,13))
            // Numbers are converted in turn, as code may do it. Of what is none, a call does nothing.
            let log = ""
            function num(name, n) { return { valueOf() { log += name; return n } } }
            function drawn(f) {
                c.reset()
                let end = ""
                try { f() } catch (e) { end = " " + e }
                let d = c.getImageData(0, 0, 20, 20).data, box = [20, 20, 0, 0]
                for (let i = 3; i < d.length; i += 4) {
                    let x = (i >> 2) % 20, y = (i >> 2) / 20 | 0
                    if (d[i] > 30)
                        box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x + 1), Math.max(box[3], y + 1)]
                }
                return box.join() + end
            }
            function path(f) { c.beginPath(); c.moveTo(1, 1); f(); c.lineTo(9, 9); c.lineTo(1, 9); c.fill() }
            const [x, y, w, h] = [num("x", 2), num("y", 3), num("w", 4), num("h", 5)]
            console.log(drawn(() => c.fillRect(x, y, w, h)), drawn(() => { c.translate(x, y); c.fillRect(0, 0, w, h) }), log)
            log = ""
            console.log(drawn(() => path(() => c.arc(x, y, w, num("s", 0), num("e", 1)))), drawn(() => c.fillRect(x)), log)
            for (const v of [null, undefined, "3", " ", "three", true, {}, [3], [3, 4], { toString: () => "3" }, NaN, Infinity])
                console.log(drawn(() => c.fillRect(v, 1, 2, 2)), drawn(() => c.fillRect(1, 1, v, 2)),
                            drawn(() => { c.translate(v, 0); c.fillRect(0, 1, 2, 2) }), drawn(() => path(() => c.lineTo(v, 4))),
                            drawn(() => path(() => c.arc(5, 5, v, 0, 3))))
            console.log(drawn(() => c.rect(1, { valueOf() { throw new Error("no") } }, 2, 2)), drawn(() => c.arc(5, 5, -1, 0, 3)))
            for (const v of [0, -1, NaN, undefined, "2"]) {
                c.reset()
                console.log(["lineWidth", "miterLimit", "shadowBlur", "shadowOffsetX", "lineDashOffset", "globalAlpha"].map(p => {
                    c[p] = 0.5
                    c[p] = v
                    return c[p]
                }).join())
            }
            for (const v of [-0.1, 1, NaN])
                try { c.createLinearGradient(0, 0, 9, v).addColorStop(v, "red"); console.log("fine") } catch (e) { console.log(String(e)) }
            // `transform` comes after the others, `shear` before them.
            for (const f of [() => c.transform(1, 0.5, 0, 1, 3, 0), () => c.transform(0, 1, -1, 0, 18, 0), () => c.shear(1, 0), () => c.shear(0, 0.5), () => c.shear(1), () => c.transform(1, 0, 0, NaN, 1, 1)])
                console.log(drawn(() => { c.translate(2, 1); c.scale(1, 2); f(); c.fillRect(1, 1, 4, 2) }),
                            drawn(() => { c.translate(2, 1); f(); c.translate(1, 2); c.fillRect(1, 1, 4, 2) }))
            // Far beyond what can be seen.
            for (const v of [1e5, 1e8, 1e10])
                console.log(drawn(() => { c.arc(10, 10, v, 0, 6.3); c.fill() }), drawn(() => { c.rotate(0.5); c.fillRect(-v, -v, 2 * v, 2 * v) }),
                            drawn(() => { c.moveTo(1, 5); c.lineTo(v, 5); c.lineTo(1, 15); c.fill() }))
            console.log(drawn(() => c.fillRect(-2e10, 5, 4e10, 5)), drawn(() => { c.moveTo(-4e8, 3); c.lineTo(4e8, 3); c.lineTo(3e8, 9); c.lineTo(-3e9, 9); c.fill() }))
            // Converting a place can add to the path, which isn't the text's.
            c.reset()
            c.fillText("x", { valueOf() { c.rect(1, 1, 8, 8); return NaN } }, 12)
            console.log(pixel(4, 4), c.isPointInPath(4, 4))
            Qt.callLater(Qt.quit)
        }
    }
}
