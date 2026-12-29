# SPDX-License-Identifier: LGPL-3.0-only
import unittest

from PIL import Image

from motion.compare import check, curtain, measure


def film(*values):
    return measure([(i * 25, Image.new("RGB", (4, 4), (v, 80, 90))) for i, v in enumerate(values)])


class MotionTests(unittest.TestCase):
    def test_one_refresh_flash(self):
        qt = film(40, 60, 80, 100, 120)
        self.assertIn("earlier picture returned", list(check("unlock", film(40, 120, 40, 80, 120), qt)))
        self.assertIn("picture outside endpoint mix", list(check("unlock", film(40, 255, 80, 120), qt)))
        self.assertEqual(list(check("unlock", film(40, 70, 120), qt)), [])

    def test_first_refresh_beside_the_threshold(self):
        qt = dict(film(0, 200), duration=35, samples=[.17] * 5 + [.6] * 4 + [.99])
        rest = 140, 168, 182, 187, 200
        for first in (15, 24, 34):
            self.assertEqual(list(check("control-center-in", film(0, first, *rest), qt)), [])

    def test_wrong_easing(self):
        fast = film(0, 120, 170, 185, 192, 196, 200)
        slow = film(0, 18, 20, 24, 30, 50, 200)
        self.assertRegex(list(check("notice", slow, fast))[0], "curve error")
        self.assertRegex(list(check("notice", fast, slow))[0], "curve error")

    def test_no_change(self):
        with self.assertRaises(ValueError):
            film(40, 40, 40)

    def test_curtain_order(self):
        role = 'get_layer_surface(wl_surface@7, "dms:lock-curtain")'
        attach = "wl_surface@7.attach(wl_buffer@8)"
        commit = "wl_surface@7.commit()"
        unlock = "unlock_and_destroy()"
        self.assertTrue(list(curtain([role, unlock, attach, commit])))
        self.assertTrue(list(curtain([role, attach, unlock, commit])))
        self.assertEqual(list(curtain([role, attach, commit, unlock, attach, commit])), [])
