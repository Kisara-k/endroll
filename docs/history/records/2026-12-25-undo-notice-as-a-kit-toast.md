---
id: 2026-12-25-undo-notice-as-a-kit-toast
title: The Undo notice is a kit toast, and every page leaves room for it
date: 2026-12-25
kind: decision
summary: The notice moves bottom right in the kit's look; pages end with a fixed free space, so their last row can always be scrolled clear of it.
tags: [viewer, design, theme-kit, undo]
related: [2026-12-22-track-and-undo, 2026-12-24-library-values-everywhere]
---

# The Undo notice is a kit toast, and every page leaves room for it

## Context
The notice was fixed at the bottom center, over pages that scroll up to the edge of the window. At
the end of a page nothing more could be scrolled, so the last row stayed under the notice, and so did
a control reached with Tab. In a narrow window it also covered the buttons of the tag list. The other
applications show such messages bottom right.

## Decision
- The notice is drawn with the kit's `.toasts` and `.toast` classes. It keeps its own stack, because
  the kit's `toast()` takes no button; the kit's messages stand above it.
- Every scrolling page ends with `--app-notice-room`, always, and stops there for the keyboard too.
- The text takes two lines at most, which that space counts on. The whole text is in the tooltip and
  in History. An error is shown whole and waits to be dismissed.

Made by the agent; the owner asked for the covering to be fixed properly.

## Alternatives considered
- Free space only while the notice shows: a page scrolled to its end jumps when the space goes.
- A bar in the layout instead of a floating notice: the page changes its height each time.
- Copying the kit's stack to join both kinds of message, as Engram does: a second copy of kit code.
  Better in the kit: a `toast()` that takes an action. Then this stack goes.

## Consequences
Pages have about 67 px of empty space after their last row.
