from random_typing import *
APP = "calendar"
NEW = seq(S(2000), K("c"), S(900))


def notes(w):
    # The description starts below the fold. A click on the footer leaves the title focused.
    w.a.move(*w.at(280, 480, where="EventDetailsModal"))
    for _ in range(10):
        w.say("wheel 1")
        w.say("sleep 70")
    w.say("sleep 700")
    w.click(lambda i: i["box"][3] > 40, kind="field", title="New event")
    w.say("sleep 300")
    if not any(d["title"] == "New event" and d["focus"] and d["focus"]["box"][3] > 40 for d in w.a.dump()):
        raise RuntimeError("The event description did not take focus")


PARTS = Typing({"title": (NEW, False), "notes": (seq(NEW, notes), True)})
