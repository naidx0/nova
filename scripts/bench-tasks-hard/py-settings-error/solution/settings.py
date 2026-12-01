"""Settings from an INI file (see README.md)."""
import configparser
import os
import re

_VAR = re.compile(r"\$\{(\w+)\}")


class SettingsError(Exception):
    pass


def _expand(value):
    return _VAR.sub(lambda m: os.environ.get(m.group(1), ""), value)


def load(path):
    parser = configparser.ConfigParser(interpolation=None)
    try:
        with open(path, encoding="utf-8") as f:
            parser.read_file(f, source=path)
    except FileNotFoundError:
        raise SettingsError(f"{path} not found") from None
    except (OSError, configparser.Error, UnicodeDecodeError) as e:
        raise SettingsError(str(e)) from e
    return {section: {key: _expand(value) for key, value in parser[section].items()} for section in parser.sections()}
