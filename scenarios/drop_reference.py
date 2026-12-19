"""Send a WAV via XDND to the SHYNKICK drop target on the isolated Xvfb display."""
import ctypes as c
from pathlib import Path
import sys
import time

x = c.CDLL("libX11.so.6")
x.XOpenDisplay.restype = c.c_void_p
display = c.c_void_p(x.XOpenDisplay(None))
assert display
root = x.XDefaultRootWindow(display)
source = x.XCreateSimpleWindow(display, root, 0, 0, 1, 1, 0, 0, 0)
x.XListProperties.restype = c.POINTER(c.c_ulong)
deadline = time.monotonic() + 8


def atom(name):
    return x.XInternAtom(display, name.encode(), 0)


def find_target(window):
    count = c.c_int()
    props = x.XListProperties(display, window, c.byref(count))
    aware = atom("XdndProxy") in props[:count.value] if props else False
    x.XFree(props)
    if aware:
        return window
    children = c.POINTER(c.c_ulong)()
    parent, tree = c.c_ulong(), c.c_ulong()
    x.XQueryTree(display, window, c.byref(tree), c.byref(parent),
                 c.byref(children), c.byref(count))
    windows = children[:count.value] if children else []
    x.XFree(children)
    for child in windows:
        target = find_target(child)
        if target:
            return target


# XEvent occupies 24 native longs. The common header takes four words.
Event = c.c_long * 24


def send(event):
    x.XSendEvent(display, proxy, 0, 0, c.byref(event))
    x.XFlush(display)


def wait_for(kind):
    event = Event()
    while time.monotonic() < deadline:
        if x.XCheckTypedEvent(display, kind, c.byref(event)):
            return event
        time.sleep(0.01)
    raise TimeoutError(f"Missing X event {kind}")


while not (target := find_target(root)):
    if time.monotonic() >= deadline:
        raise TimeoutError("No reference drop target")
    time.sleep(0.03)

data = c.POINTER(c.c_ulong)()
kind, fmt, count, remaining = c.c_ulong(), c.c_int(), c.c_ulong(), c.c_ulong()
x.XGetWindowProperty(display, target, atom("XdndProxy"), 0, 1, 0, 0,
                     c.byref(kind), c.byref(fmt), c.byref(count),
                     c.byref(remaining), c.byref(data))
proxy = data[0]
x.XFree(data)
rx, ry, child = c.c_int(), c.c_int(), c.c_ulong()
x.XTranslateCoordinates(display, target, root, 320, 250,
                       c.byref(rx), c.byref(ry), c.byref(child))
position = (rx.value << 16) | ry.value
uri = atom("text/uri-list")
selection = atom("XdndSelection")
x.XSetSelectionOwner(display, selection, source, 0)
send(Event(33, 0, 0, 0, target, atom("XdndEnter"), 32, source, 5 << 24, uri))
while True:
    send(Event(33, 0, 0, 0, target, atom("XdndPosition"), 32, source, 0,
               position, 0, atom("XdndActionCopy")))
    status = wait_for(33)
    assert status[5] == atom("XdndStatus")
    if status[8] & 1:
        break
    time.sleep(0.03)
send(Event(33, 0, 0, 0, target, atom("XdndDrop"), 32, source))
request = wait_for(30)
assert request[5:8] == [proxy, selection, uri]
payload = (Path(sys.argv[1]).as_uri() + "\r\n").encode()
x.XChangeProperty(display, proxy, request[8], uri, 8, 0, payload, len(payload))
send(Event(31, 0, 0, 0, *request[5:10]))
finished = wait_for(33)
assert finished[5] == atom("XdndFinished") and finished[8] == 1
