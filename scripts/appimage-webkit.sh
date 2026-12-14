#!/bin/sh
# The AppImage carries the build machine's WebKitGTK. Below 2.52 the desktop pet
# leaves trails of itself (KB-0438) and a video going full screen ended the app
# (KB-0436), so the AppImage is built where the WebKit is 2.52 or later (Ubuntu
# 24.04's updates). Fails the build when the runner gives an older one.
set -e
v=$(dpkg-query -W -f='${Version}' libwebkit2gtk-4.1-0)
echo "WebKitGTK for the AppImage: $v"
if dpkg --compare-versions "$v" lt 2.52; then
  echo "::error::The AppImage would carry WebKitGTK $v; it needs 2.52 or later (KB-0438, KB-0436). Build it on Ubuntu 24.04 or newer."
  exit 1
fi
