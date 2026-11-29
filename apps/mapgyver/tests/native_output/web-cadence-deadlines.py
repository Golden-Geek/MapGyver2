"""Join the numbered Web fixture to the production scheduler's exact software deadlines."""

import argparse
import json
from pathlib import Path
import runpy


def jsonl(path):
    with path.open(encoding="utf8") as stream:
        return [json.loads(line) for line in stream]


def analyze(run, capture):
    report = json.loads((run / "report.json").read_text(encoding="utf8"))
    window = report["metrics"]["sampleQpc"]
    consumer = jsonl(run / "consumer" / "consumer.jsonl")
    config, = [row for row in consumer if row["kind"] == "consumer_config"]
    if config["qpc_frequency"] != window["frequency"]:
        raise ValueError("receiver clock differs from the measured window")
    handle, = {
        row["frame"]["spout_image"]["shared_handle"]
        for row in consumer
        if row["kind"] == "consumer_frame"
    }

    producer = jsonl(capture)
    start, = [row for row in producer if row["kind"] == "capture"]
    end, = [row for row in producer if row["kind"] == "capture_end"]
    if start["format_version"] != 1 or start["process_id"] != report["pid"]:
        raise ValueError("capture must belong to the measured app process")
    if start["qpc_frequency"] != window["frequency"]:
        raise ValueError("producer clock differs from the measured window")
    events = [row["event"] for row in producer if row["kind"] == "diagnostic"]
    health = end["summary"]["diagnostics"]
    if health["written"] != len(events) or health["drained"] != len(events):
        raise ValueError("the native capture did not retain every event")
    if health["clock_failures"] or health["dropped_full"] or health["queued"]:
        raise ValueError("the native capture lost events or clock observations")
    outputs = [event["Output"] for event in events if "Output" in event]
    output_id, = {
        row["output"]
        for row in outputs
        if (row["spout_image"] or {}).get("shared_handle") == handle
    }

    root = Path(__file__).resolve().parents[4]
    deadlines = runpy.run_path(str(root / "tools/mapgyver/production_deadlines.py"))
    result = deadlines["analyze_deadlines"](
        [event["Schedule"] for event in events if "Schedule" in event],
        outputs,
        {"begin_qpc": window["begin"], "end_qpc": window["end"]},
        window["frequency"],
        (output_id,),
    )
    result.pop("slots", None)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    result = analyze(args.run, args.capture)
    report = json.dumps(result, indent=2) + "\n"
    (args.run / "software-deadlines.json").write_text(report, encoding="utf8")
    print(report, end="")
    return 0 if result["submission_verdict"] is True else 1


if __name__ == "__main__":
    raise SystemExit(main())
