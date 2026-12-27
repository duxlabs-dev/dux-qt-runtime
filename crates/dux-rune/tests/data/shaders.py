"""Records what Qt draws for the calendar's shaders into shaders.txt.

    python3 shaders.py <folder with the .frag.qsb files> [qml]

One line per shader: its name, its uniforms, and every sixth pixel of a 96x96 box over black, by row. Samplers all
get the picture of `SOURCE`, drawn at 32x32.
"""

import pathlib
import subprocess
import sys
import tempfile

SIZE, STEP = 96, 6
SOURCE = """Item { id: src; x: 400; width: 32; height: 32
    Rectangle { width: 32; height: 32; color: "#4080c0" }
    Rectangle { width: 16; height: 16; color: "#ff8040" }
    Rectangle { x: 16; y: 16; width: 16; height: 16; color: "#ffffff" }
    Rectangle { x: 10; y: 4; width: 4; height: 24; color: "#20c040" } }
  ShaderEffectSource { id: tex; sourceItem: src; x: 440; width: 32; height: 32 }"""
BOX = "widthPx=96;heightPx=96"
SHADERS = {
    "circular_image": BOX,
    "clock_knockout": "hoursFirstRect=.05,.05,.4,.4;hoursSecondRect=.4,.05,.5,.5;minutesFirstRect=.05,.4,.5,.5;"
    "minutesSecondRect=.45,.45,.5,.5;lightColor=.9,.8,.5,1;darkColor=.2,.1,.4,1",
    "edge_blur": "columns=1;sigma=3;strength=1;texels=32,32",
    "elevation_rect": BOX + ";borderWidth=2;rectPx=16,14,60,56;cornerRadius=4,12,20,28;fillColor=.9,.5,.2,.8;"
    "borderColor=.2,.6,1,1;shadowColor=.3,.9,.4,.8;shadowParam=12,1,2,5;ambientParam=6,1,.4,0",
    "color_swatch": BOX + ";ringWidthPx=5;checkerPx=8;showChecker=1;fillColor=.9,.4,.2,.6;secondaryFill=.2,.7,.4,.8;"
    "tertiaryFill=.3,.3,.9,1;ringColor=1,1,1,.7;checkerLight=.9,.9,.9,1;checkerDark=.5,.5,.5,1",
    "loading_indicator": "color=.8,.4,.9,1;offset=0,0;sizePx=96;unitPx=40;fromRow=0;toRow=1;progress=.4;angle=.7;"
    "rows=2;samples=32",
    "circular_wavy_progress": BOX + ";radiusPx=38;waveCount=9;ampPx=3;phase=.6;theta0=-1.57;sweep=3.6;"
    "trackStart=3.9;trackStop=6;lineWidthPx=6;trackWidthPx=5;showTrack=1;showProgress=1;fillColor=.9,.5,.2,1;"
    "trackColor=.3,.4,.8,.7;pastStart=5;pastStop=6;showPast=1;dimOpacity=.4;markerAngle=5;markerOn=1;markerReachPx=7",
    "ripple": BOX + ";rippleCenterX=40;rippleCenterY=50;rippleRadius=38;rippleOpacity=.6;offsetX=0;offsetY=0;"
    "parentWidth=96;parentHeight=96;rippleCol=.4,.8,1,1;cornerRadiiPx=10,20,30,0",
    "wave_progress": BOX + ";value=.55;actualValue=.4;phase=.5;ampPx=8;wavelengthPx=30;lineWidthPx=7;showActual=1;"
    "fillColor=.9,.5,.2,1;trackColor=.3,.4,.8,1;playheadColor=1,1,1,1;actualColor=.3,.9,.4,1;showHandle=1;"
    "handleWidthPx=4;handleHeightPx=44;handleColor=1,.9,.6,1;handleGapPx=3;limit=.85;pastHatch=1;dimOpacity=.4;"
    "hatchColor=1,.2,.2,1;hatchPeriodPx=6;trackGapPx=3;roundEnds=1;showPlayhead=1;showStopDot=1;"
    "stopDotColor=1,1,0,1;mirrored=0",
}
SAMPLERS = {
    "circular_image": ["source"],
    "edge_blur": ["source"],
    "loading_indicator": ["profiles"],
    "clock_knockout": ["hoursFirst", "hoursSecond", "minutesFirst", "minutesSecond"],
}


def effect(i, name, uniforms, folder):
    props = [f"property variant {s}: tex" for s in SAMPLERS.get(name, [])]
    for u in uniforms.split(";"):
        key, value = u.split("=")
        n = value.count(",") + 1
        # Not a colour, which Qt would premultiply.
        props.append(f"property {'real' if n == 1 else 'var'} {key}: " + (value if n == 1 else f"Qt.vector{n}d({value})"))
    x, y = i % 3 * SIZE, i // 3 * SIZE
    shader = (folder / f"{name}.frag.qsb").resolve()
    return (
        f'ShaderEffect {{ x: {x}; y: {y}; width: {SIZE}; height: {SIZE}; fragmentShader: "file://{shader}"; '
        + "; ".join(props)
        + " }"
    )


def main():
    folder, qml = pathlib.Path(sys.argv[1]), (sys.argv[2:] or ["qml"])[0]
    with tempfile.TemporaryDirectory() as tmp:
        shot = f"{tmp}/shot.bmp"
        items = "\n".join(effect(i, n, u, folder) for i, (n, u) in enumerate(SHADERS.items()))
        page = f"""import QtQuick
Window {{ x: 4; y: 40; width: 480; height: {3 * SIZE}; visible: true
  flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus
  Rectangle {{ id: root; anchors.fill: parent; color: "black"
  {SOURCE}
  {items}
  }}
  Timer {{ interval: 500; running: true
    onTriggered: root.grabToImage(r => {{ r.saveToFile("{shot}"); Qt.quit() }}, Qt.size(480, {3 * SIZE})) }} }}"""
        pathlib.Path(f"{tmp}/shot.qml").write_text(page)
        subprocess.run([qml, f"{tmp}/shot.qml"], check=True, timeout=20)
        bmp = pathlib.Path(shot).read_bytes()
    start, width, height = (int.from_bytes(bmp[at : at + 4], "little", signed=True) for at in (10, 18, 22))
    depth = int.from_bytes(bmp[28:30], "little") // 8
    stride = (width * depth + 3) // 4 * 4

    def pixel(x, y):
        row = height - 1 - y if height > 0 else y
        at = start + row * stride + x * depth
        return bmp[at : at + 3][::-1].hex()

    lines = []
    for i, (name, uniforms) in enumerate(SHADERS.items()):
        x, y = i % 3 * SIZE, i // 3 * SIZE
        at = range(STEP // 2, SIZE, STEP)
        lines.append(f"{name} {uniforms} " + "".join(pixel(x + dx, y + dy) for dy in at for dx in at))
    pathlib.Path(__file__).with_name("shaders.txt").write_text("\n".join(lines) + "\n")


main()
