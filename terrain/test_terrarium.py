import unittest

from PIL import Image
from terrarium import convert, decode


def synthetic(z, x, y):
    image = Image.new("RGBA", (256, 256), (128, 100, 0, 255))
    image.putpixel((0, 0), (128, x * 10 + y, 0, 255))
    return image


class Terrarium(unittest.TestCase):
    def test_decoding(self):
        self.assertEqual(decode((127, 255, 128, 255)), -0.5)
        self.assertEqual(decode((128, 0, 0, 255)), 0)
        self.assertIsNone(decode((0, 0, 0, 255)))
        self.assertIsNone(decode((128, 1, 0, 0)))

    def test_neighbor_edges(self):
        tile = convert(2, 1, 1, 8, synthetic)
        east = convert(2, 2, 1, 8, synthetic)
        south = convert(2, 1, 2, 8, synthetic)
        self.assertEqual(tile["lon"][-1], east["lon"][0])
        self.assertEqual(tile["lat"][-1], south["lat"][0])
        self.assertEqual(tile["heights_m"][-1][-1], 22)
        self.assertEqual(tile["heights_m"][-1], south["heights_m"][0])
        for left, right in zip(tile["heights_m"], east["heights_m"]):
            self.assertEqual(left[-1], right[0])

    def test_world_edges(self):
        tile = convert(0, 0, 0, 4, synthetic)
        self.assertEqual(tile["lon"], [-180, -90, 0, 90, 180])
        self.assertAlmostEqual(tile["lat"][0], 85.05112878)
        self.assertAlmostEqual(tile["lat"][-1], -85.05112878)
        self.assertEqual(tile["heights_m"][-1][0], 100)
        for row in tile["heights_m"]:
            self.assertEqual(row[0], row[-1])


if __name__ == "__main__":
    unittest.main()
