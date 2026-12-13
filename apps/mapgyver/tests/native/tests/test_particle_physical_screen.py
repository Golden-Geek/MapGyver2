"""Exact Screen Present joins do not substitute a near timestamp or a Preview frame."""

import json
from pathlib import Path
import runpy
import tempfile
import unittest


SCREEN = runpy.run_path(str(Path(__file__).resolve().parents[1] / "particle_physical_screen.py"))
PID = 240
DEVICE = {"runtime": "test", "generation": 1}
CSV = "ProcessID,SwapChainAddress,QPCTime,Dropped,MsUntilDisplayed,MsBetweenDisplayChange,PresentMode\n"


def token(serial):
    return {"device": DEVICE, "serial": serial}


def output(serial, begin, *, output_id=2):
    return {
        "token": token(serial), "output": output_id, "outcome": "Accepted",
        "consumer_api": {"begin": begin, "end": begin + 10},
        "window_present": {"generation": 1, "addresses": [0x100, 0x200, 0x300]},
    }


class ScreenPresentation(unittest.TestCase):
    def test_exact_display_drop_and_missing_counts(self):
        with tempfile.TemporaryDirectory() as root:
            directory = Path(root)
            case = {
                "begin": token(6), "end": token(10), "physicalWindow": {"output": 2},
                "physicalDisplay": {"refresh_rate": {"numerator": 60, "denominator": 1}},
                "liveBlackout": {"lit": token(11), "dark": token(13), "recovered": token(14)},
            }
            (directory / "case.json").write_text(json.dumps(case))
            (directory / "screen-present-collector.json").write_text(json.dumps({
                "pid": PID, "exitCode": 0, "forcedCleanup": False,
            }))
            steps = [
                {"event": {"Procedure": {"token": token(serial), "step_ns": 10}}}
                for serial in range(6, 11)
            ]
            outputs = [
                {"event": {"Output": output(serial, serial * 100)}}
                for serial in range(6, 10)
            ]
            outputs.extend([
                {"event": {"Output": output(12, 1200)}},
                {"event": {"Output": output(14, 1400, output_id=1)}},
            ])
            for serial in (*range(6, 10), 11, 12, 13, 14):
                work = []
                if serial not in (12, 14):
                    work.append({"Render": {"stage": "Composite", "target": 81}})
                if serial not in (11, 13):
                    work.append({"Convert": [2, 81]})
                coverage = {"status": "Valid", "recorded": len(work), "requested": len(work)}
                outputs.extend([
                    {"event": {"FrameCpu": {"token": token(serial), "generation": {"plan": 1}}}},
                    {"event": {"Gpu": {
                        "token": token(serial), "context": "Renderer", "status": "Valid", "passes": coverage,
                        "begin": 1000000000000000000, "end": 1000000000007000000, "frequency": 1000000000,
                    }}},
                    *({"event": {"GpuPass": {"token": token(serial), "work": entry}}} for entry in work),
                ])
            footer = {"kind": "capture_end", "summary": {
                "duration_limit": False,
                "diagnostics": {"queued": 0, "dropped_full": 0, "clock_failures": 0},
            }}
            trace = [{"kind": "capture", "process_id": PID, "qpc_frequency": 10000000}]
            trace.extend(steps + outputs + [footer])
            # Preview's unrelated row cannot satisfy Screen 9. A near miss on the
            # same Screen alias is counted as unmatched. Frame 10 has no API call.
            rows = (
                f"{PID},0x100,605,0,10,16.666,Hardware: Independent Flip\n"
                f"{PID},0x200,705,1,NA,NA,Composed: Flip\n"
                f"{PID},0x100,805,0,NA,NA,Composed: Flip\n"
                f"{PID},0x400,905,0,10,16.666,Composed: Flip\n"
                f"{PID},0x100,899,0,10,16.666,Composed: Flip\n"
            )
            (directory / "screen-present.csv").write_text(CSV + rows)
            (directory / "screen-present.stderr.log").touch()
            (directory / "native-1.jsonl").write_text(
                "\n".join(json.dumps(row, separators=(",", ":")) for row in trace) + "\n"
            )
            verified = SCREEN["timing"](directory, directory)
            result = verified["summary"]
            self.assertEqual(verified["acceptedSerials"], [6, 7, 8, 9])
            # Screen Present 12 delivers the composition written in batch 11.
            # The Preview Present at 14 does not deliver batch 13 to the Screen.
            self.assertEqual(verified["blackoutAcceptedSerials"], [11])
            self.assertEqual(result["rendererGpuWithScreenPresent"]["p95_ms"], 7.0)
            self.assertEqual(result["presentsByMode"], {
                "Hardware: Independent Flip": {"displayed": 1, "dropped": 0, "displayTimeUnavailable": 0},
                "Composed: Flip": {"displayed": 0, "dropped": 1, "displayTimeUnavailable": 1},
            })
            self.assertEqual({
                name: result[name] for name in (
                    "advancing", "accepted", "unmatchedAccepted", "dropped",
                    "displayTimeUnavailable", "displayed", "unmatchedRowsOnMeasuredAliases",
                )
            }, {
                "advancing": 5, "accepted": 4, "unmatchedAccepted": 1, "dropped": 1,
                "displayTimeUnavailable": 1, "displayed": 1, "unmatchedRowsOnMeasuredAliases": 1,
            })
            joined = (directory / "screen-present-joined.jsonl").read_text().splitlines()
            self.assertEqual(json.loads(joined[0])["displayQpc"], "100605")
            self.assertEqual(json.loads(joined[0])["presentMode"], "Hardware: Independent Flip")
            self.assertEqual(json.loads(joined[-1])["sourceSerial"], 9)

    def test_retry_uses_the_most_recent_write_of_its_exact_texture(self):
        def batch(reads=(), writes=(), valid=True, plan=1):
            count = len(reads) + len(writes)
            return {"reads": set(reads), "writes": set(writes), "pass_count": count, "plan": plan,
                    "coverage": {"status": "Valid", "requested": count,
                                 "recorded": count if valid else 0}}
        sources = SCREEN["screen_sources"]({
            5: batch(writes=[81]),
            6: batch(writes=[79]),
            7: batch(reads=[81]),
            8: batch(reads=[81], writes=[81]),
            9: batch(writes=[79], valid=False),
            10: batch(reads=[81]),
            11: batch(writes=[81]),
            12: batch(reads=[81], plan=2),
        })
        self.assertEqual(sources, {7: 5, 8: 8})

    def test_duplicate_alias_claims_fail(self):
        rows = CSV + (
            f"{PID},0x100,605,0,10,16.66,Hardware: Independent Flip\n"
            f"{PID},0x200,606,0,10,16.66,Hardware: Independent Flip\n"
        )
        _, groups, _ = SCREEN["PRESENTMON"]["_read"](rows, PID, 10000000)
        with self.assertRaisesRegex(AssertionError, "Multiple ETW rows"):
            SCREEN["match_calls"]({6: output(6, 600)}, groups)


if __name__ == "__main__":
    unittest.main()
