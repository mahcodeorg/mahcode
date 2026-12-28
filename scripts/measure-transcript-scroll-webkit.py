#!/usr/bin/env python3
"""WebKitGTK half of measure-transcript-scroll.mjs (run it with ENGINE=webkit).

Shows the harness in a WebKit view inside the headless compositor, hands GTK
wheel events and prints one JSON result per scenario. Needs the system's
python-gobject and webkit2gtk-4.1. SMOOTH=0 turns off the wheel animation,
WHY=1 prints the frames that moved.
"""
import json
import os
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import Gdk, GLib, Gtk, WebKit2  # noqa: E402

origin, scenarios = sys.argv[1], json.loads(sys.argv[2])


def wait(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.002)


def evaluate(expression):
    done = []

    def finish(view, result):
        done.append(view.evaluate_javascript_finish(result).to_string())

    view.evaluate_javascript(f"JSON.stringify({expression}) ?? 'null'", -1, None, None, None, finish)
    while not done:
        GLib.MainContext.default().iteration(True)
    return json.loads(done[0])


def wheel_up():
    """One wheel notch. The headless seat has no pointer, so GTK is handed the event itself."""
    event = Gdk.Event.new(Gdk.EventType.SCROLL)
    event.scroll.window = view.get_window()
    event.scroll.send_event = 1
    event.scroll.time = int(time.monotonic() * 1000) & 0xFFFFFFFF
    event.scroll.x, event.scroll.y = 900.0, 500.0
    event.scroll.direction = Gdk.ScrollDirection.UP
    device = Gdk.Display.get_default().get_default_seat().get_pointer()
    if device:
        event.set_device(device)
        event.set_source_device(device)
    Gtk.main_do_event(event)


window = Gtk.Window()
view = WebKit2.WebView()
view.get_settings().set_enable_smooth_scrolling(os.environ.get("SMOOTH", "1") == "1")
window.add(view)
window.fullscreen()
window.show_all()
wait(1)
print(json.dumps({"engine": f"WebKitGTK {WebKit2.get_major_version()}.{WebKit2.get_minor_version()}"}), flush=True)

# Clicks of the wheel, seconds apart.
PACE = {"slow": 0.1, "fast": 0.016}

for index, (input_name, delay, variant) in enumerate(scenarios):
    view.load_uri(f"{origin}/?delay={delay}&run={index}&avatar={1 if variant else 0}")
    wait(2.5 if variant else 1.5)
    if variant == "avatar-stream":
        evaluate("window.__stream()")
    evaluate("window.__scroll.start()")
    started = time.monotonic()
    while time.monotonic() - started < 7:
        wheel_up()
        wait(PACE[input_name])
        if evaluate('!window.__probe.hasMore && document.querySelector(".scroll-thin").scrollTop < 1'):
            break
    wait(0.6)
    name = f"webkit {input_name} {delay} {variant or 'plain'}"
    print(json.dumps({"name": name, **evaluate("window.__scroll.stop()")}), flush=True)
    if os.environ.get("WHY"):
        print(evaluate("window.__why ?? []"), file=sys.stderr)
