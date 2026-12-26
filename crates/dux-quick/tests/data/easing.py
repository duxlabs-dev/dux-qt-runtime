from pathlib import Path
from PySide6.QtCore import QEasingCurve as Curve, QPointF

with Path(__file__).with_suffix(".txt").open("w") as out:
    for kind in range(47):
        for amplitude, overshoot, period in [(1, 1.70158, .3), (1.7, 2, .45), (.4, 1, .2)][:3 if 29 <= kind <= 40 else 1]:
            curve = Curve(Curve.Type(kind))
            curve.setAmplitude(amplitude)
            curve.setOvershoot(overshoot)
            curve.setPeriod(period)
            if kind == 46:
                for x, y in [(0, 0), (.3, .5), (.5, .4), (1, 1)]:
                    curve.addTCBSegment(QPointF(x, y), .2, .3, .4)
            if kind == 45:
                curve.addCubicBezierSegment(QPointF(.1, .45), QPointF(.2, .8), QPointF(.5, .5))
                curve.addCubicBezierSegment(QPointF(.8, .1), QPointF(.9, .7), QPointF(1, 1))
            print(kind, amplitude, overshoot, period, *(curve.valueForProgress(i / 16) for i in range(17)), file=out)
