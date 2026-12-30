#!/bin/sh
# Double-click this on a Mac. It starts the app if it isn't running, then opens it, signed in.
cd "$(dirname "$0")" && ./bin/studio3d app open
