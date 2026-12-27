"""Qt's half of run.py: `qt.py Cost.qml CASE ROUNDS`, with PySide6. Its scene graph draws into Qt's Null RHI."""
import json, os, struct, sys, time

os.environ.update(QT_QUICK_BACKEND="rhi", QSG_RHI_BACKEND="null", QSG_RENDER_LOOP="basic", QT_QPA_PLATFORM="offscreen",
                  QT_QPA_UPDATE_IDLE_TIME="0")
from PySide6.QtCore import Q_ARG, QCoreApplication, QEvent, QEventLoop, QMetaObject, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView, QQuickWindow, QSGRendererInterface

path, case, rounds = sys.argv[1:]
app = QGuiApplication([])
QQuickWindow.setGraphicsApi(QSGRendererInterface.Null)
view = QQuickView()
view.setSource(QUrl.fromLocalFile(path))
view.show()
root, frames = view.rootObject(), []
view.frameSwapped.connect(lambda: frames.append(1))
counters = open(os.environ["PROBE_COUNTERS"], "rb", buffering=0)


def cost():
    counters.seek(0)
    return time.thread_time_ns(), *struct.unpack("<3q", counters.read(24))


def turn():
    app.processEvents()
    QCoreApplication.sendPostedEvents(None, QEvent.DeferredDelete)
    app.processEvents()


def frame():
    frames.clear()
    view.update()
    end = time.time() + 20
    while not frames:
        app.processEvents(QEventLoop.WaitForMoreEvents)
        if time.time() > end:
            sys.exit("no frame")


def call(name, *args):
    QMetaObject.invokeMethod(root, name, *[Q_ARG("QVariant", a) for a in args])


def tell(what, before, n=1):
    ran, count, size, held = (b - a for a, b in zip(before, cost()))
    print(json.dumps({"case": case, "what": what, "ms": ran / 1e6 / n, "allocs": count / n, "kb": size / 1024 / n,
                      "live_kb": held / 1024}), flush=True)


for _ in range(5):
    turn()
    frame()
for r in range(1 if case == "typing" else int(rounds)):
    call("prepare", case, r)
    turn()
    frame()
    turn()
    before = cost()
    call("make")
    frame()
    tell("make", before)
    turn()
    frame()
    turn()
    tell("rest", before)
    if case != "items":
        for i in range(20):
            call("step", i)
            frame()
        start = cost()
        for i in range(20, 120):
            call("step", i)
            frame()
        tell("step", start, 100)
    call("clear")
    for _ in range(3):
        turn()
        frame()
    tell("left", before)
sys.stdout.flush()
os._exit(0)
