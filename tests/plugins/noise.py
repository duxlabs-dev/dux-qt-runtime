"""Lines of the logs that tell nothing about a plugin."""
import re

# What only one of them says because of where they run, or in words of its own.
NOISE = re.compile(r'''ext-background-effect-v1|wayland\.buffer|rendercontrol|idle_notify|service\.polkit|dbus(\.objectmanager)?:|I3SOCK|I3\ event\ socket
    |failed to open device /dev/dri|gesture_state|QThreadStorage|Qt Quick Layouts:|^INFO|^DEBUG|timed\ out\ after|pipewire|MESA|^TU:|libEGL
    |Unable\ to\ query\ the\ screenshot|^\s*Used\ by\ the|Replace\ it\ with|^$''', re.X)


def plain(line):
    """The line without what differs from run to run, or None for noise."""
    s = re.sub(r'\x1b\[[0-9;]*m', '', line).strip()
    if NOISE.search(s):
        return None
    s = re.sub(r'0x[0-9a-f]+', '<at>', s)
    s = re.sub(r'\b\d{10,}\b|\bpid[ =:]*\d+', '<n>', s)
    s = re.sub(r'(_QMLTYPE|_QML)_\d+', r'\1', s)
    return re.sub(r'file://\S*?/vfs/[0-9a-f]+/qs/', 'file:///box/config/', s)
