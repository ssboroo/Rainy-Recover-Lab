import unittest
from hybrid_classify import classify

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

if __name__ == "__main__":
    unittest.main()
