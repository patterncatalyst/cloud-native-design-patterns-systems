#!/usr/bin/env python3
"""Generate the Appendix C figure for the ack window of example 16."""
import generate_diagram as g
g.OUT = "../assets/diagrams"

frames = [{"x": 30 + i * 52, "y": 44, "w": 46, "h": 40, "style": "box",
           "lines": [str(i + 1)]} for i in range(16)]

g.emit("16-ws-ack-window", 880, 380,
    bands=[
        {"x": 10, "y": 10, "w": 860, "h": 132, "fill": "#eef4fb",
         "label": "Ack window: frames seq 1 to 16 sent to one client, none acked"},
    ],
    nodes=frames + [
        {"x": 30, "y": 100, "w": 120, "h": 34, "style": "sub",
         "lines": ["last acked: 0"]},
        {"x": 690, "y": 100, "w": 170, "h": 34, "style": "accent",
         "lines": ["window full: 16 unacked"]},
        {"x": 300, "y": 175, "w": 280, "h": 52, "style": "accent",
         "lines": ["Next update needs a slot", "send would exceed ACK_WINDOW"]},
        {"x": 30, "y": 275, "w": 400, "h": 78, "style": "user",
         "lines": ["must-deliver session",
                   "close 1008, retain for resume",
                   "(10 s, 256 frames)"]},
        {"x": 470, "y": 275, "w": 390, "h": 78, "style": "box",
         "lines": ["live feed session",
                   "skip the update, no seq",
                   "seq stays gap-free, skipped counter +1"]},
    ],
    edges=[
        {"x1": 60, "y1": 100, "x2": 53, "y2": 85, "dashed": True},
        {"x1": 790, "y1": 100, "x2": 809, "y2": 85, "amber": True},
        {"x1": 775, "y1": 134, "x2": 580, "y2": 190, "amber": True},
        {"x1": 360, "y1": 227, "x2": 230, "y2": 275, "label": "must-deliver", "lx": -40},
        {"x1": 520, "y1": 227, "x2": 650, "y2": 275, "label": "live feed", "lx": 36},
    ],
    notes=[
        {"x": 30, "y": 372, "size": 11, "color": "#888888",
         "text": "Ack{seq} trims every frame up to seq and reopens the window."},
    ],
)
