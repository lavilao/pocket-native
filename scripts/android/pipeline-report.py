#!/usr/bin/env python3
"""Summarize saved Vulkan logs without clearing or modifying device data.

Usage: python3 scripts/android/pipeline-report.py cold/log.txt warm/log.txt
Only creations taking at least 100 ms are logged. A listed recipe is NOT a
confirmed driver-cache hit, and an absent slow ID is NOT proof of a hit either.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re

SLOW = re.compile(r"a slow pipeline: (\d+) ms(?:, (.*))?")
FIELD = re.compile(r"\b(id|recipe|recorded|repeat|vertex|fragment)=([a-z0-9]+)")


def report(text):
    slow = []
    caches = {"loaded": [], "saved": []}
    errors = []
    for line in text.splitlines():
        match = SLOW.search(line)
        if match:
            item = {"ms": int(match[1]), **dict(FIELD.findall(match[2] or ""))}
            slow.append(item)
        match = re.search(r"(\d+) KiB of compiled pipelines (loaded|saved) (?:from|to) ", line)
        if match:
            caches[match[2]].append(int(match[1]))
        if re.search(r"\b(?:ERROR|FATAL)\b|allocation has failed|could not make a pipeline|pipeline failed", line):
            errors.append(line)
    identified = [item for item in slow if "id" in item]
    return {
        "started": text.splitlines()[0] if text.splitlines() else None,
        "loaded_kib": caches["loaded"],
        "saved_kib": caches["saved"],
        "slow_count": len(slow),
        "slow_ms": sum(item["ms"] for item in slow),
        "slow_max_ms": max((item["ms"] for item in slow), default=0),
        "identified_count": len(identified),
        "recorded_slow_count": sum(item.get("recorded") == "true" for item in slow),
        "repeat_slow_count": sum(item.get("repeat") == "true" for item in slow),
        "speed_samples": [int(value) for value in re.findall(r"\bspeed (\d+)%", text)],
        "errors": errors,
        "slow": slow,
    }


def compare(previous, current):
    earlier = {item["id"] for item in previous["slow"] if "id" in item}
    repeated = [item for item in current["slow"] if item.get("id") in earlier]
    return {
        "comparable": bool(previous["identified_count"] and current["identified_count"]),
        "previously_slow_ids": sorted({item["id"] for item in repeated}),
        "previously_slow_creations": len(repeated),
        "previously_slow_ms": sum(item["ms"] for item in repeated),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", type=Path, nargs="+")
    parser.add_argument("--json", action="store_true", dest="as_json")
    args = parser.parse_args()
    results = []
    for path in args.logs:
        parsed = report(path.read_text(encoding="utf-8", errors="replace"))
        result = {"path": str(path), **parsed}
        if results:
            result["versus_previous"] = compare(results[-1], parsed)
        results.append(result)
    if args.as_json:
        print(json.dumps(results, indent=2))
        return
    for result in results:
        print(f"\n{result['path']}")
        print(f"  Cache loaded (KiB): {result['loaded_kib']}; saved: {result['saved_kib']}")
        print(f"  Slow creations: {result['slow_count']}, {result['slow_ms'] / 1000:.3f} s total; max {result['slow_max_ms']} ms")
        print(f"  Identified: {result['identified_count']}; recorded recipes: {result['recorded_slow_count']}; recreated in process: {result['repeat_slow_count']}")
        print(f"  Speed sample counts (%: count): {dict(sorted(Counter(result['speed_samples']).items()))}")
        print(f"  Errors: {len(result['errors'])}")
        if "versus_previous" in result:
            diff = result["versus_previous"]
            if diff["comparable"]:
                print(f"  Same source/state slow in previous log: {diff['previously_slow_creations']} creations, {diff['previously_slow_ms'] / 1000:.3f} s")
            else:
                print("  Identity comparison unavailable: legacy or no identified slow creations.")
    print("\nListed recipes are not confirmed driver-cache hits. Compare the same route/settings.")


if __name__ == "__main__":
    main()
