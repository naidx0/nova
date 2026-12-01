# app

`python app.py` starts the (pretend) server with the settings from `settings.ini` next to it and prints one line,
`listening on HOST:PORT (data in DIR)`.

`settings.load(path)` reads an INI file into `{section: {key: value}}`:

- values may reference environment variables as `${NAME}`; an unset variable expands to the empty string;
- a missing file raises `SettingsError("<path> not found")`;
- a file that cannot be parsed raises `SettingsError` with the parser's own message, so the line at fault can be found.

Run `python -m unittest` for the tests.
