#!/bin/bash
# mac_message.sh [start]: does a real message of this Mac work, from a program that is signed as Nova is, without an account?
# It makes "Message Test.app", which has an id of its own. Only with `start` it opens, and then the Mac asks the person.
set -euo pipefail
ID=local.message-test
HERE=$(cd "$(dirname "$0")" && pwd); TO=$HERE/../target/message-test; APP="$TO/Message Test.app"; SAYS=$TO/says.txt
mkdir -p "$APP/Contents/MacOS"
clang -fobjc-arc -Wall -Wextra -Wno-unused-parameter -mmacosx-version-min=13.0 -framework Cocoa -framework UserNotifications \
  -o "$APP/Contents/MacOS/message-test" "$HERE/mac_message.m"
/usr/bin/python3 - "$APP/Contents/Info.plist" "$ID" <<'PY'
import plistlib, sys
plistlib.dump({"CFBundleDisplayName": "Message Test", "CFBundleName": "Message Test", "CFBundleExecutable": "message-test",
 "CFBundleIdentifier": sys.argv[2], "CFBundlePackageType": "APPL", "CFBundleShortVersionString": "1", "CFBundleVersion": "1",
 "LSMinimumSystemVersion": "13.0"}, open(sys.argv[1], "wb"))
PY
codesign --force --sign - -r="designated => identifier \"$ID\"" "$APP"
codesign --verify --deep --strict "$APP"
echo "made $APP"
[ "${1:-}" = start ] || { echo "nothing was opened. With the word start the Mac asks the person."; exit 0; }
: > "$SAYS"
open -n -W "$APP" --args "$SAYS"
cat "$SAYS"
grep -q END "$SAYS"
