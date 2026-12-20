"""Capture the owned Screen pixels and join its exact native Presents to Windows display events."""

import argparse
from bisect import bisect_right
from collections import defaultdict
import json
from pathlib import Path
import re
import runpy
import sys


HERE = Path(__file__).resolve().parent
TOOLS = HERE.parents[3] / "tools" / "mapgyver"
PRESENTMON = runpy.run_path(str(TOOLS / "presentmon_data.py"))
CAPTURE = runpy.run_path(str(TOOLS / "production_presentmon_capture.py"))


def pixels(directory, pid, bounds):
    from PIL import ImageGrab

    sys.path.insert(0, str(HERE.parent / "native_output"))
    from window_state import snapshot

    def owned_output():
        windows = snapshot(pid, require_output_owner=True)
        assert len(windows) == 1, "Expected exactly one native Screen window owned by the fixture"
        window = windows[0]
        assert window["visible"] and not window["minimized"] and window["bounds"] == bounds
        assert window["hwnd"] == window["sample_owner_hwnd"] and window["center_rgb"]
        output = re.fullmatch(r"MapGyver 2 output ([1-9][0-9]*)", window["title"])
        assert output, "Expected the native Screen's output ID in its window title"
        return {"hwnd": window["hwnd"], "output": int(output[1])}

    witness = owned_output()
    left, top = bounds["left"], bounds["top"]
    width, height = bounds["extent"]["width"], bounds["extent"]["height"]
    image = ImageGrab.grab(bbox=(left, top, left + width, top + height), all_screens=True)
    assert image.size == (width, height) and owned_output() == witness
    directory.mkdir()
    image.save(directory / "pixels.png")
    return witness


def observations(traces, case, pid):
    begin, end = case["begin"], case["end"]
    output_id = case["physicalWindow"]["output"]
    assert end["device"] == begin["device"] and begin["serial"] <= end["serial"]
    advancing, calls, batches = set(), {}, {}
    frequency = None
    for trace in sorted(traces.glob("native-*.jsonl")):
        with trace.open("rb") as rows:
            header = json.loads(next(rows))
            assert header["kind"] == "capture" and header["process_id"] == pid
            assert frequency in (None, header["qpc_frequency"])
            frequency = header["qpc_frequency"]
            footer = None
            for line in rows:
                assert footer is None, "Unexpected row after the trace footer"
                if b'"kind":"capture_end"' in line:
                    footer = json.loads(line)["summary"]
                    continue
                if not any(marker in line for marker in (
                    b'"Procedure":', b'"Output":', b'"GpuPass":', b'"Gpu":', b'"FrameCpu":',
                )):
                    continue
                event = json.loads(line).get("event")
                if not event:
                    continue
                kind, row = next(iter(event.items()))
                token = row.get("token")
                if not token or token["device"] != begin["device"] or token["serial"] < begin["serial"]:
                    continue
                serial = token["serial"]
                batch = batches.setdefault(serial, {"writes": set(), "reads": set(), "pass_count": 0})
                if kind == "Procedure" and row["step_ns"] > 0 and serial <= end["serial"]:
                    advancing.add(serial)
                if kind == "Output" and row["output"] == output_id:
                    assert serial not in calls, "Duplicate Screen attempt for one submission"
                    calls[serial] = row
                record_batch(batch, kind, row, output_id)
            assert footer and not footer["duration_limit"], "Expected a complete native trace"
            assert footer["diagnostics"]["queued"] == footer["diagnostics"]["dropped_full"] == 0
            assert footer["diagnostics"]["clock_failures"] == 0
    assert advancing and frequency
    return frequency, advancing, calls, batches


def record_batch(batch, kind, row, output_id):
    if kind == "FrameCpu":
        batch["plan"] = row["generation"]
    elif kind == "Gpu" and row["context"] == "Renderer":
        batch["coverage"] = row["passes"] if row["status"] == "Valid" else None
        if batch["coverage"] is not None:
            batch["gpu_ms"] = 1000 * (row["end"] - row["begin"]) / row["frequency"]
    elif kind == "GpuPass":
        work = row["work"]
        batch["pass_count"] += 1
        render = work.get("Render")
        if render and render["stage"] == "Composite":
            batch["writes"].add(render["target"])
        convert = work.get("Convert")
        if convert and convert[0] == output_id:
            batch["reads"].add(convert[1])


def screen_sources(batches):
    """Trace each conversion's input back to its last composition write."""
    sources, written = {}, {}
    plan = None
    for serial, batch in sorted(batches.items()):
        coverage = batch.get("coverage")
        complete = (coverage and coverage["status"] == "Valid"
                    and coverage["requested"] == coverage["recorded"] == batch["pass_count"])
        if batch.get("plan") != plan or not complete:
            written.clear()
        plan = batch.get("plan")
        if not complete or plan is None:
            continue
        for texture in batch["writes"]:
            written[texture] = serial
        if len(batch["reads"]) == 1:
            source = written.get(next(iter(batch["reads"])))
            if source is not None:
                sources[serial] = source
    return sources


def match_calls(calls, groups):
    by_address = defaultdict(list)
    for serial, row in calls.items():
        identity, api = row["window_present"], row["consumer_api"]
        if identity is None:
            continue
        addresses = identity["addresses"]
        assert identity["generation"] > 0 and len(addresses) == 3 and all(addresses)
        assert api and 0 < api["begin"] <= api["end"]
        for address in set(addresses):
            by_address[hex(address)].append((api["begin"], api["end"], serial))
    matched, unmatched = {}, 0
    for address, intervals in by_address.items():
        intervals.sort()
        assert all(left[1] < right[0] for left, right in zip(intervals, intervals[1:])), "Overlapping Present intervals"
        starts = [interval[0] for interval in intervals]
        for row in groups.get(address, ()):
            if not starts[0] <= row.qpc <= intervals[-1][1]:
                continue
            index = bisect_right(starts, row.qpc) - 1
            if row.qpc > intervals[index][1]:
                unmatched += 1
                continue
            serial = intervals[index][2]
            assert serial not in matched, "Multiple ETW rows claim one Screen Present call"
            matched[serial] = row
    return matched, unmatched


def timing(directory, traces):
    case = json.loads((directory / "case.json").read_text(encoding="utf-8"))
    collector = json.loads((directory / "screen-present-collector.json").read_text(encoding="utf-8"))
    assert collector["exitCode"] == 0 and not collector["forcedCleanup"], collector
    csv, _ = CAPTURE["decode_stream"]((directory / "screen-present.csv").read_bytes())
    stderr, _ = CAPTURE["decode_stream"]((directory / "screen-present.stderr.log").read_bytes())
    pid = collector["pid"]
    frequency, advancing, calls, batches = observations(traces, case, pid)
    sources = screen_sources(batches)
    headers, groups, row_count = PRESENTMON["_read"](csv, pid, frequency)
    mode_column = [header.strip().casefold() for header in headers].index("presentmode")
    loss = PRESENTMON["loss_observation"](csv, stderr)
    matched, unmatched = match_calls(calls, groups)
    accepted, displayed, delivery_ms = set(), set(), []
    blackout = case.get("liveBlackout")
    blackout_accepted = set()
    gpu_ms = {serial: batches[serial].get("gpu_ms") for serial in advancing}
    displays = []
    modes = defaultdict(lambda: {"displayed": 0, "dropped": 0, "displayTimeUnavailable": 0})
    counts = dict(unmatchedAccepted=0, dropped=0, displayTimeUnavailable=0,
                  duplicateDisplays=0, unidentifiedAccepted=0, displayedAfterRetry=0)
    # Include the cached retry after the last measured content batch. The content
    # ID comes from the source texture's last write, which can precede this Present.
    first, last = min(advancing), max(advancing)
    with (directory / "screen-present-joined.jsonl").open("w", encoding="utf-8") as joined:
        for serial, call in sorted(calls.items()):
            content = sources.get(serial)
            row = matched.get(serial)
            mode = row.raw[mode_column] if row is not None else None
            presented = call["outcome"] == "Accepted"
            if (blackout and presented and call["window_present"] is not None and content is not None
                    and blackout["lit"]["serial"] <= content <= blackout["recovered"]["serial"]):
                blackout_accepted.add(content)
            if content not in advancing and not first <= serial <= last:
                continue
            if presented and content is None:
                counts["unidentifiedAccepted"] += 1
            if presented and content in advancing:
                accepted.add(content)
                counts["unmatchedAccepted"] += row is None
                counts["dropped"] += row is not None and row.dropped
                counts["displayTimeUnavailable"] += row is not None and not row.dropped and row.display_qpc is None
                if row is not None:
                    outcome = "dropped" if row.dropped else (
                        "displayed" if row.display_qpc is not None else "displayTimeUnavailable"
                    )
                    modes[mode][outcome] += 1
                if content != serial and gpu_ms[content] is not None:
                    gpu_ms[content] += batches[serial]["gpu_ms"]
                if call["consumer_api"]:
                    api = call["consumer_api"]
                    delivery_ms.append((api["end"] - api["begin"]) * 1000 / frequency)
                if row is not None and row.display_qpc is not None:
                    counts["duplicateDisplays"] += content in displayed
                    counts["displayedAfterRetry"] += content != serial
                    displayed.add(content)
                    displays.append((content, row.display_qpc))
            joined.write(json.dumps({
                "token": {"device": case["begin"]["device"], "serial": serial},
                "sourceSerial": content,
                "outcome": call["outcome"],
                "presentQpc": str(row.qpc) if row is not None else None,
                "presentMode": mode,
                "dropped": row.dropped if row is not None else None,
                "displayQpc": str(row.display_qpc) if row is not None and row.display_qpc is not None else None,
            }) + "\n")
    times = [qpc for _, qpc in displays]
    gaps = [(right - left) * 1000 / frequency for left, right in zip(times, times[1:])]
    rate = case["physicalDisplay"]["refresh_rate"]
    refresh_ms = 1000 * rate["denominator"] / rate["numerator"]
    return {
        "acceptedSerials": sorted(accepted),
        "blackoutAcceptedSerials": sorted(blackout_accepted),
        "summary": {
            "output": case["physicalWindow"]["output"],
            "advancing": len(advancing),
            "accepted": len(accepted),
            **counts,
            "displayed": len(displayed),
            "presentsByMode": dict(modes),
            "presentApi": PRESENTMON["_distribution"](delivery_ms),
            "rendererGpuWithScreenPresent": PRESENTMON["_distribution"](
                [value for value in gpu_ms.values() if value is not None]
            ),
            "reorderedOrSimultaneous": sum(gap <= 0 for gap in gaps) + sum(
                current[0] < prior[0] for prior, current in zip(displays, displays[1:])
            ),
            "displayGapsOverOneRefresh": sum(gap > 1.5 * refresh_ms for gap in gaps),
            "displayInterval": PRESENTMON["_distribution"](gaps),
            "presentMonRows": row_count,
            "unmatchedRowsOnMeasuredAliases": unmatched,
            "presentMonLoss": loss,
        },
    }


def extension_timing(directory, traces):
    case = json.loads((directory / "capture.json").read_text(encoding="utf-8"))
    collector = json.loads((directory / "screen-present-collector.json").read_text(encoding="utf-8"))
    assert collector["exitCode"] == 0 and not collector["forcedCleanup"], collector
    csv, _ = CAPTURE["decode_stream"]((directory / "screen-present.csv").read_bytes())
    stderr, _ = CAPTURE["decode_stream"]((directory / "screen-present.stderr.log").read_bytes())
    pid = collector["pid"]
    assert pid == case["pid"]

    window = case["window"]
    first, end = window["firstSlot"], window["firstSlot"] + window["slots"]
    output_id = case["physicalWindow"]["output"]
    scheduled, outputs, batches = {}, {}, {}
    trace, = traces.glob("native-*.jsonl")
    with trace.open("rb") as rows:
        header = json.loads(next(rows))
        assert header["kind"] == "capture" and header["process_id"] == pid
        frequency = header["qpc_frequency"]
        footer = None
        for line in rows:
            assert footer is None, "Unexpected row after the trace footer"
            if b'"kind":"capture_end"' in line:
                footer = json.loads(line)["summary"]
            if not any(marker in line for marker in (
                b'"Schedule":', b'"Output":', b'"GpuPass":', b'"Gpu":', b'"FrameCpu":',
            )):
                continue
            event = json.loads(line).get("event", {})
            if not event:
                continue
            slot = event.get("Schedule")
            if (slot and slot["cadence"] == window["cadence"] and slot["device"] == window["device"]
                    and first <= slot["frame_index"] < end and slot["disposition"] == "Submitted"):
                serial = slot["token"]["serial"]
                assert serial not in scheduled
                scheduled[serial] = slot
            kind, row = next(iter(event.items()))
            token = row.get("token")
            if not token or token["device"] != window["device"]:
                continue
            serial = token["serial"]
            if kind == "Output" and row["output"] == output_id and row["window_present"]:
                assert serial not in outputs, "Duplicate physical Screen Present for one submission"
                outputs[serial] = row
            batch = batches.setdefault(serial, {"writes": set(), "reads": set(), "pass_count": 0})
            record_batch(batch, kind, row, output_id)
    assert footer and not footer["duration_limit"] and scheduled
    assert footer["diagnostics"]["queued"] == footer["diagnostics"]["dropped_full"] == 0
    assert footer["diagnostics"]["clock_failures"] == 0
    sources = screen_sources(batches)
    calls = {serial: row for serial, row in outputs.items() if sources.get(serial) in scheduled}
    assert calls, "No physical Screen Present was joined to measured source work"
    headers, groups, row_count = PRESENTMON["_read"](csv, pid, frequency)
    mode_column = [header.strip().casefold() for header in headers].index("presentmode")
    loss = PRESENTMON["loss_observation"](csv, stderr)
    matched, unmatched = match_calls(calls, groups)
    accepted = {serial for serial, row in calls.items() if row["outcome"] == "Accepted"}
    accepted_slots, displayed, dropped, missing_time, late = {}, {}, 0, 0, 0
    with (directory / "screen-present-joined.jsonl").open("w", encoding="utf-8") as joined:
        for serial, call in sorted(calls.items()):
            source = sources[serial]
            slot = scheduled[source]
            frame = slot["frame_index"]
            present = matched.get(serial)
            if serial in accepted and frame not in accepted_slots:
                accepted_slots[frame] = serial
                late += call["consumer_api"]["end"] >= slot["clock"]["Qpc"]["slot_end_qpc"]
            if serial in accepted and present:
                if present.dropped:
                    dropped += 1
                elif present.display_qpc is not None:
                    displayed.setdefault(frame, []).append(present.display_qpc)
                else:
                    missing_time += 1
            joined.write(json.dumps({
                "serial": serial, "sourceSerial": source, "slot": frame, "accepted": serial in accepted,
                "presentQpc": str(present.qpc) if present else None,
                "displayQpc": str(present.display_qpc) if present and present.display_qpc is not None else None,
                "presentMode": present.raw[mode_column] if present else None,
                "dropped": present.dropped if present else None,
            }) + "\n")
    times = [values[0] for _, values in sorted(displayed.items())]
    gaps = [float((right - left) * 1000 / frequency) for left, right in zip(times, times[1:])]
    rate = case["physicalDisplay"]["refresh_rate"]
    refresh_ms = 1000 * rate["denominator"] / rate["numerator"]
    return {
        "output": output_id, "scheduled": window["slots"], "submitted": len(scheduled),
        "accepted": len(accepted_slots), "acceptedSlots": sorted(accepted_slots), "late": late,
        "displayed": len(displayed), "dropped": dropped,
        "unmatchedAccepted": len(accepted - matched.keys()), "displayTimeUnavailable": missing_time,
        "displayIntervalMs": PRESENTMON["_distribution"](gaps),
        "duplicateDisplays": sum(len(values) - 1 for values in displayed.values()),
        "displayGapsOverOneRefresh": sum(gap > 1.5 * refresh_ms for gap in gaps),
        "reorderedOrSimultaneous": sum(gap <= 0 for gap in gaps),
        "presentMonRows": row_count, "unmatchedRowsOnMeasuredAliases": unmatched, "presentMonLoss": loss,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_subparsers(dest="command", required=True)
    sample = command.add_parser("pixels")
    sample.add_argument("directory", type=Path)
    sample.add_argument("pid", type=int)
    sample.add_argument("bounds", type=json.loads)
    for measurement in ("timing", "extension-timing"):
        measure = command.add_parser(measurement)
        measure.add_argument("directory", type=Path)
        measure.add_argument("traces", type=Path)
    options = parser.parse_args()
    if options.command == "pixels":
        result = pixels(options.directory, options.pid, options.bounds)
    else:
        measure = extension_timing if options.command == "extension-timing" else timing
        result = measure(options.directory, options.traces)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
