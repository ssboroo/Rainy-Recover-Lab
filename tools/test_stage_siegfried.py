import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile
import stage_siegfried

class StageTests(unittest.TestCase):
    def run_case(self, name, valid=True, bad_digest=False):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / "test.zip"
            with zipfile.ZipFile(archive, "w") as z:
                z.writestr(name, b"sample")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            lock = {"assets":[{"name":archive.name,"sha256":"0"*64 if bad_digest else digest}]}
            output = root / "output"
            with patch.object(Path, "read_text", return_value=json.dumps(lock)):
                if valid:
                    stage_siegfried.stage(root, output)
                    self.assertEqual((output/"test"/name).read_bytes(), b"sample")
                else:
                    with self.assertRaises(ValueError):
                        stage_siegfried.stage(root, output)
                    self.assertFalse(output.exists())
    def test_valid(self):
        self.run_case("data/signature.sig")
    def test_traversal(self):
        self.run_case("../escape", False)
    def test_absolute(self):
        self.run_case("/escape", False)
    def test_windows_device(self):
        self.run_case("CON.txt", False)
    def test_digest(self):
        self.run_case("valid", False, True)

if __name__ == "__main__":
    unittest.main()
