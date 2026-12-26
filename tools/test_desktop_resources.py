"""Offline checks for WPF resource and widget references. Windows runs --smoke."""
from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET


DESKTOP = Path(__file__).resolve().parents[1] / "desktop"
X = "{http://schemas.microsoft.com/winfx/2006/xaml}"


class DesktopResources(unittest.TestCase):
    def setUp(self):
        self.pages = list(DESKTOP.glob("*.xaml"))
        self.markup = "\n".join(file.read_text(encoding="utf-8") for file in self.pages)
        self.code = "\n".join(file.read_text(encoding="utf-8") for file in DESKTOP.glob("*.cs"))
        self.tree = ET.parse(DESKTOP / "Studio.xaml")
        self.names = {node.get(X + "Name") for node in self.tree.iter() if node.get(X + "Name")}

    def test_resource_files_have_code_behind(self):
        for path in self.pages:
            with self.subTest(path=path):
                page = ET.parse(path)
                name = page.getroot().attrib[X + "Class"].split(".")[-1]
                code = Path(str(path) + ".cs").read_text(encoding="utf-8")
                self.assertIn("partial class " + name, code)
                self.assertIn("InitializeComponent();", code)

    def test_static_brush_and_style_references(self):
        for path in self.pages:
            text = path.read_text(encoding="utf-8")
            defined = set(re.findall(r'x:Key="([^"]+)"', text))
            refs = set(re.findall(r"\{StaticResource ([\w]+)\}", text))
            self.assertEqual(refs - defined, set(), path)

    def test_theme_covers_named_colors(self):
        themed = re.findall(r'Set\("(\w+)", "(#[A-F0-9]{6})", "(#[A-F0-9]{6})"', self.code)
        keys = {row[0] for row in themed}
        self.assertEqual(len(keys), len(themed))
        keys.update(re.findall(r'Resources\["(\w+)"\]\s*=', self.code))
        used = set(re.findall(r"\{DynamicResource (\w+)\}", self.markup))
        self.assertEqual(used - keys, set())

    def test_icon_references(self):
        icons = set(re.findall(r"public static readonly Geometry (\w+)", self.code))
        used = set(re.findall(r"\{x:Static local:Icons\.(\w+)\}", self.markup))
        self.assertEqual(used - icons, set())

    def test_export_kinds_match_engine(self):
        rust = (DESKTOP.parent / "src" / "carve.rs").read_text(encoding="utf-8")
        kinds = rust.split("pub const EXPORTABLE:", 1)[1].split("];", 1)[0]
        desktop = self.code.split("HashSet<string> ExportKinds =", 1)[1].split("};", 1)[0]
        self.assertEqual(set(re.findall(r'"([^"]+)"', kinds)), set(re.findall(r'"([^"]+)"', desktop)))

    def test_event_sources(self):
        events = "Click|Checked|Unchecked|SelectionChanged|TextChanged|SizeChanged|PreviewKeyDown"
        wired = re.findall(r"\b([A-Z]\w*)\.(?:" + events + r")\s*\+=", self.code)
        self.assertGreater(len(wired), 30)
        self.assertEqual(set(wired) - self.names, set())

    def test_named_actions_are_wired(self):
        buttons = self.tree.findall(".//{*}Button")
        for button in buttons:
            name = button.attrib[X + "Name"]
            self.assertIn(name + ".Click +=", self.code, name)


if __name__ == "__main__":
    unittest.main()
