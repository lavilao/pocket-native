"""Standard-library tests: python3 scripts/android/test_pipeline_report.py"""

from pathlib import Path
import runpy
import unittest

module = runpy.run_path(str(Path(__file__).with_name("pipeline-report.py")))
report, compare = module["report"], module["compare"]


class PipelineReportTests(unittest.TestCase):
    def test_legacy_logs_do_not_invent_cache_hits_or_identities(self):
        parsed = report("\n".join([
            "35430 KiB of compiled pipelines loaded from /cache/title/game.vk-cache",
            "a slow pipeline: 1190 ms",
            "a slow pipeline: 1400 ms",
            "speed 7%, rendered 298 of 300 frames",
            "speed 100%, rendered 300 of 300 frames",
            "35500 KiB of compiled pipelines saved to /cache/title/game.vk-cache",
        ]))
        self.assertEqual(parsed["loaded_kib"], [35430])
        self.assertEqual(parsed["saved_kib"], [35500])
        self.assertEqual(parsed["slow_count"], 2)
        self.assertEqual(parsed["slow_ms"], 2590)
        self.assertEqual(parsed["slow_max_ms"], 1400)
        self.assertEqual(parsed["identified_count"], 0)
        self.assertEqual(parsed["recorded_slow_count"], 0)
        self.assertEqual(parsed["speed_samples"], [7, 100])
        self.assertFalse(compare(parsed, parsed)["comparable"])

    def test_recipes_and_same_process_recreations_are_distinct(self):
        parsed = report("\n".join([
            "a slow pipeline: 1200 ms, id=aa recipe=01 recorded=true repeat=false vertex=11 fragment=22",
            "a slow pipeline: 1100 ms, id=aa recipe=02 recorded=true repeat=true vertex=11 fragment=22",
            "a slow pipeline: 700 ms, id=bb recipe=03 recorded=false repeat=false vertex=11 fragment=33",
        ]))
        self.assertEqual(parsed["identified_count"], 3)
        self.assertEqual(parsed["recorded_slow_count"], 2)
        self.assertEqual(parsed["repeat_slow_count"], 1)
        self.assertEqual(parsed["slow"][0]["fragment"], "22")

    def test_comparison_uses_source_state_not_manifest_alias(self):
        cold = report("a slow pipeline: 1200 ms, id=aa recipe=01 recorded=false repeat=false vertex=11 fragment=22")
        warm = report("\n".join([
            "a slow pipeline: 1100 ms, id=aa recipe=02 recorded=true repeat=false vertex=11 fragment=22",
            "a slow pipeline: 900 ms, id=bb recipe=03 recorded=false repeat=false vertex=11 fragment=33",
        ]))
        result = compare(cold, warm)
        self.assertTrue(result["comparable"])
        self.assertEqual(result["previously_slow_ids"], ["aa"])
        self.assertEqual(result["previously_slow_creations"], 1)
        self.assertEqual(result["previously_slow_ms"], 1100)

    def test_errors_and_untracked_pass(self):
        parsed = report("\n".join([
            "a slow pipeline: 200 ms, untracked render pass",
            "[WARN] A host memory allocation has failed",
            "[ERROR] could not make a pipeline",
        ]))
        self.assertEqual(parsed["slow_count"], 1)
        self.assertEqual(parsed["identified_count"], 0)
        self.assertEqual(len(parsed["errors"]), 2)

    def test_empty_log(self):
        parsed = report("")
        self.assertIsNone(parsed["started"])
        self.assertEqual(parsed["slow_max_ms"], 0)
        self.assertEqual(parsed["errors"], [])


if __name__ == "__main__":
    unittest.main()
