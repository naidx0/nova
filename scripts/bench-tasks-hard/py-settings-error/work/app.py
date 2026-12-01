"""app.py: start the pretend server with settings.ini from this folder."""
import os
import sys

from settings import SettingsError, load


def main():
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "settings.ini")
    try:
        cfg = load(path)
    except SettingsError as e:
        print(f"app: {e}", file=sys.stderr)
        return 1
    server = cfg["server"]
    print(f"listening on {server['host']}:{server['port']} (data in {server['data_dir']})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
