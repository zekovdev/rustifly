from copy import deepcopy
import unittest

from windows_pair import compare


def trace(pid):
    samples = [dict(ts=1+i*0.5, fg=True, minimized=False, size=[800,600],
                    proc={pid:[i*0.01, 4*1048576, 8*1048576, 10*1048576]},
                    eng={f"pid_{pid}_eng_3D": i*50000}, level=0.1)
               for i in range(7)]
    return dict(quality=5, offset=45, volume=35, client=[0,0,800,600],
                logical=8, active_device=[0], same_track=True, start=48,
                formats=[dict(codec="flac")], Playing=dict(samples=samples),
                Paused=dict(samples=[dict(s, level=0) for s in deepcopy(samples)]))


class WindowsPairTests(unittest.TestCase):
    def test_matched_time_and_units(self):
        pair = compare(trace("22"), trace("77"))
        row = pair["Playing"]["paired"]["foreground"][0]
        self.assertAlmostEqual(row["cpu"], 0.25)
        self.assertEqual(row["gpu"], 1)
        self.assertEqual(row["private"], 4)
        self.assertEqual(row["working"], 10)
        self.assertEqual(row["commit"], 8)
        self.assertEqual(row["signal"], 7)
        self.assertEqual(pair["Paused"]["paired"]["foreground"][1]["signal"], 0)

    def test_focus_changes_split_intervals(self):
        a, b = trace("2"), trace("3")
        b["Playing"]["samples"][2]["fg"] = False
        for trace_ in [a, b]:
            for s in trace_["Playing"]["samples"][-2:]:
                s["fg"] = False
        pair = compare(a, b)["Playing"]
        self.assertEqual(pair["unmatched"], 3)
        self.assertEqual(pair["paired"]["foreground"][1]["seconds"], 1)
        self.assertEqual(pair["paired"]["background"][0]["seconds"], 0.5)

    def test_quality_mismatch_or_missing_gpu_is_not_zero(self):
        a, b = trace("3"), trace("4")
        b["quality"] = 4
        with self.assertRaises(ValueError):
            compare(a, b)
        b["quality"] = 5
        b["Paused"]["samples"][1]["eng"] = {}
        with self.assertRaises(ValueError):
            compare(a, b)


if __name__ == "__main__":
    unittest.main()
