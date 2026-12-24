import unittest
from hybrid_classify import classify, suggest_route

def evidence(*ids):
    return {"files":[{"errors":"","matches":[{"ns":"pronom","id":i} for i in ids]}]}

class HybridTests(unittest.TestCase):
    def test_agreement(self):
        self.assertEqual(classify("native-candidate\tfmt/18",evidence("fmt/18"))["status"],"agreement")
    def test_single(self):
        self.assertEqual(classify("",evidence("fmt/18"))["status"],"single-engine")
    def test_conflict(self):
        self.assertEqual(classify("native-candidate\tfmt/18",evidence("fmt/19"))["status"],"ambiguous")
    def test_unknown(self):
        self.assertEqual(classify("",evidence("UNKNOWN"))["status"],"unknown")
    def test_duplicates(self):
        self.assertEqual(classify("native-candidate\tfmt/18\nnative-candidate\tfmt/18",evidence("fmt/18"))["candidates"],["fmt/18"])
    def test_error(self):
        with self.assertRaises(ValueError):
            classify("",{"files":[{"errors":"read failed"}]})
    def test_multiple_files(self):
        with self.assertRaises(ValueError):
            classify("",{"files":[{},{}]})

class RouteTests(unittest.TestCase):
    def route(self, native, *mimes):
        ext = {"files":[{"errors":"","matches":[{"ns":"pronom","id":"fmt/18","mime":m} for m in mimes]}]}
        return suggest_route(classify(native, ext), ext)
    def test_agreed_png(self):
        self.assertEqual(self.route("native-candidate\tfmt/18","image/png")["extension"],"png")
    def test_conflicting_mime(self):
        self.assertEqual(self.route("native-candidate\tfmt/18","image/png","image/jpeg")["extension"],"bin")
    def test_single_engine(self):
        self.assertIsNone(self.route("","image/png")["diagnostic"])
    def test_unknown_mime(self):
        self.assertEqual(self.route("native-candidate\tfmt/18","application/unknown")["extension"],"bin")
    def test_conflicting_puid(self):
        self.assertIsNone(self.route("native-candidate\tfmt/19","image/png")["diagnostic"])
    def test_missing_mime(self):
        self.assertEqual(self.route("native-candidate\tfmt/18",None)["extension"],"bin")

if __name__ == "__main__":
    unittest.main()
