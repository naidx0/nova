#!/bin/sh
# For .claude/settings.json. `begin`: a session in the cloud has the hook of git. `asks`: what an agent wants to run comes in,
# and only what pushes is looked at. Ends with 2 when it may not go.
root=$(cd "$(dirname "$0")/../../.." && pwd)
case "$1" in
begin)
  [ "$CLAUDE_CODE_REMOTE" = true ] || exit 0
  [ -n "$(git -C "$root" config core.hooksPath)" ] || git -C "$root" config core.hooksPath tools/cloud/hooks ;;
asks)
  said=$(cat)
  case "$said" in *git*push*) ;; *) exit 0 ;; esac
  py=python3; "$py" -c "" 2> /dev/null || py=python
  printf '%s' "$said" | "$py" "$root/.claude/skills/verify/tools/before-push.py" --claude
  # Only its own no stops an agent. A machine without Python is no reason.
  [ $? = 2 ] && exit 2; exit 0 ;;
esac
