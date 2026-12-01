import os
import tempfile
import unittest
from unittest import mock

from settings import SettingsError, load


class LoadTest(unittest.TestCase):
    def write(self, text):
        fd, path = tempfile.mkstemp(suffix=".ini")
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        self.addCleanup(os.remove, path)
        return path

    def test_sections_and_env_expansion(self):
        path = self.write("[server]\nhost = 127.0.0.1\ndata_dir = ${APP_DATA}/cache\n")
        with mock.patch.dict(os.environ, {"APP_DATA": "/var/app"}):
            self.assertEqual(load(path), {"server": {"host": "127.0.0.1", "data_dir": "/var/app/cache"}})

    def test_missing_file(self):
        path = os.path.join(tempfile.gettempdir(), "no-such-settings-file.ini")
        with self.assertRaises(SettingsError) as cm:
            load(path)
        self.assertEqual(str(cm.exception), f"{path} not found")


if __name__ == "__main__":
    unittest.main()
