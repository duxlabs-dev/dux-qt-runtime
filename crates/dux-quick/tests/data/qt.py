"""Shared offscreen harness for the fixture recorders (PySide6 6.12)."""
import os
os.environ.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software", TZ="UTC")
from PySide6.QtCore import QUrl, QObject
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickItem
from PySide6.QtQml import QQmlComponent, QQmlEngine

app = QGuiApplication([])
engine = QQmlEngine()
def make(body):
    component = QQmlComponent(engine)
    component.setData(("import QtQuick\n" + body).encode(), QUrl("file:///Case.qml"))
    if component.isError():
        raise RuntimeError(component.errorString())
    obj = component.create()
    if obj is None:
        raise RuntimeError(component.errorString())
    QObject.setParent(obj, engine)
    component.setParent(engine)
    obj.component = component
    return obj

import atexit
import shiboken6
atexit.register(shiboken6.delete, engine)
