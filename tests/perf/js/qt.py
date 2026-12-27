"""Qt's half of run.py: `qt.py Cases.qml CASE`, with PySide6."""
import json, os, sys, time

os.environ["QT_QPA_PLATFORM"] = "offscreen"
from PySide6.QtCore import Q_ARG, Q_RETURN_ARG, QMetaObject, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlComponent, QQmlEngine

path, case = sys.argv[1:]
app = QGuiApplication([])
engine = QQmlEngine()
component = QQmlComponent(engine, QUrl.fromLocalFile(path))
root = component.create()
if not root:
    sys.exit(component.errorString())


def run(n):
    start = time.thread_time_ns()
    got = QMetaObject.invokeMethod(root, "run", Q_RETURN_ARG("QVariant"), Q_ARG("QVariant", case), Q_ARG("QVariant", n))
    return time.thread_time_ns() - start, got


QMetaObject.invokeMethod(root, "prepare")
if case != "nothing":
    result, n = run(60)[1], 60
    while run(n)[0] < 20e6:
        n *= 2
    print(json.dumps({"result": result, "us": min(run(n)[0] for _ in range(12)) / 1e3 / n}), flush=True)
os._exit(0)
