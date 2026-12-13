"""Join a particle take's native timing with independent Windows and NVIDIA samples."""

import argparse
import bisect
import collections
import csv
from datetime import datetime
import json
from pathlib import Path
import statistics


def load_frames(trace, case):
    start, stop = case["begin"], case["end"]
    assert start["device"] == stop["device"]
    advancing = set()
    gpu = {}
    header = footer = None

    with trace.open("rb") as rows:
        for index, line in enumerate(rows):
            if index == 0:
                header = json.loads(line)
            if b'"Procedure":' in line:
                row = json.loads(line).get("event", {}).get("Procedure")
                if row and row["step_ns"] > 0 and in_window(row, start, stop):
                    advancing.add(row["token"]["serial"])
            if b'"Gpu":' in line:
                row = json.loads(line).get("event", {}).get("Gpu")
                if row and row["context"] == "Renderer" and row["status"] == "Valid" and in_window(row, start, stop):
                    gpu[row["token"]["serial"]] = row
            if b'"kind":"capture_end"' in line:
                footer = json.loads(line)
    assert header and header["kind"] == "capture"
    assert footer and not footer["summary"]["duration_limit"]
    assert footer["summary"]["diagnostics"]["dropped_full"] == 0
    assert footer["summary"]["diagnostics"]["queued"] == 0

    frames = []
    for serial in advancing:
        if serial not in gpu:
            continue
        row = gpu[serial]
        if row["submitted_qpc"] is None or row["completed_qpc"] is None:
            continue
        frames.append(
            {
                "serial": serial,
                "begin": row["submitted_qpc"],
                "end": row["completed_qpc"],
                "gpuMs": 1000 * (row["end"] - row["begin"]) / row["frequency"],
            }
        )
    frames.sort(key=lambda frame: frame["begin"])
    assert frames
    return header, len(advancing), frames


def in_window(row, start, stop):
    token = row["token"]
    return token["device"] == start["device"] and start["serial"] <= token["serial"] <= stop["serial"]


def load_engine_samples(path, app_pid, frequency):
    samples = []
    with path.open(encoding="utf-8-sig") as rows:
        for line in rows:
            if not line.endswith("\n"):
                break
            sample = json.loads(line)
            assert sample["qpcFrequency"] == frequency
            matches = [
                engine for engine in sample["engines"]
                if engine["engineType"] == "3d" and engine["physical"] == 0 and engine["engine"] == 0
            ]
            valid = all(
                type(engine["utilization"]) in (int, float) and 0 <= engine["utilization"] <= 100
                for engine in matches
            )
            # Preserve the interval boundary even when PDH reports an invalid value.
            owners = [engine for engine in matches if engine["pid"] != app_pid]
            samples.append(
                {
                    "qpc": int(sample["qpc"]),
                    "localTime": datetime.fromisoformat(sample["localTime"]),
                    "valid": valid,
                    "fixture": sum(engine["utilization"] for engine in matches if engine["pid"] == app_pid) if valid else None,
                    "other": sum(engine["utilization"] for engine in owners) if valid else None,
                    "owners": owners,
                    "frames": 0,
                    "overBudget": 0,
                    "longFrames": 0,
                    "maxGpuMs": 0,
                }
            )
    assert len(samples) >= 2
    assert all(a["qpc"] < b["qpc"] for a, b in zip(samples, samples[1:]))
    return samples


def load_nvidia_samples(path, engines, frequency):
    wall_times = [sample["localTime"] for sample in engines]
    assert all(a <= b for a, b in zip(wall_times, wall_times[1:]))
    readings = []
    with path.open(encoding="utf-8-sig", newline="") as file:
        for row in csv.DictReader(file, skipinitialspace=True):
            try:
                when = datetime.strptime(row["timestamp"], "%Y/%m/%d %H:%M:%S.%f").replace(tzinfo=wall_times[0].tzinfo)
                if when < wall_times[0] or when > wall_times[-1]:
                    continue
                nearby = bisect.bisect_left(wall_times, when)
                anchor = engines[nearby]
                qpc = anchor["qpc"] + int((when - anchor["localTime"]).total_seconds() * frequency)
                readings.append(
                    {
                        "qpc": qpc,
                        "clockMHz": float(row["clocks.current.graphics [MHz]"]),
                        "memoryClockMHz": float(row["clocks.current.memory [MHz]"]),
                        "temperatureC": float(row["temperature.gpu"]),
                        "powerWatts": float(row["power.draw [W]"]),
                        "utilization": float(row["utilization.gpu [%]"]),
                        "state": row["pstate"],
                        "hardwareSlowdown": row["clocks_event_reasons.hw_slowdown"],
                        "hardwareThermal": row["clocks_event_reasons.hw_thermal_slowdown"],
                        "softwareThermal": row["clocks_event_reasons.sw_thermal_slowdown"],
                        "powerCap": row["clocks_event_reasons.sw_power_cap"],
                        "powerBrake": row["clocks_event_reasons.hw_power_brake_slowdown"],
                    }
                )
            except (KeyError, ValueError, TypeError):
                # Tools can end their final record while the parent is closing them.
                if None not in row.values():
                    raise
    assert readings
    return readings


def summary(values):
    if not values:
        return None
    return {
        "minimum": round(min(values), 3),
        "median": round(statistics.median(values), 3),
        "maximum": round(max(values), 3),
    }


def analyze(trace, case_path, engine_path, nvidia_path):
    case = json.loads(case_path.read_text(encoding="utf-8"))
    header, advancing, frames = load_frames(trace, case)
    frequency = header["qpc_frequency"]
    engines = load_engine_samples(engine_path, header["process_id"], frequency)
    nvidia = load_nvidia_samples(nvidia_path, engines, frequency)
    qpcs = [sample["qpc"] for sample in engines]
    nvidia_qpcs = [sample["qpc"] for sample in nvidia]
    start, finish = frames[0]["begin"], frames[-1]["end"]

    def relevant(index):
        return index > 0 and index < len(qpcs) and start <= qpcs[index - 1] and qpcs[index] <= finish

    without_sample = 0
    invalid_engine_sample = 0
    for frame in frames:
        # Windows reports average usage over a sample interval. Classify by
        # the interval in which the frame was submitted, without attributing
        # that usage to an individual D3D command.
        index = bisect.bisect_left(qpcs, frame["begin"])
        if not relevant(index):
            without_sample += 1
            continue
        sample = engines[index]
        if not sample["valid"]:
            invalid_engine_sample += 1
            continue
        sample["frames"] += 1
        sample["maxGpuMs"] = max(sample["maxGpuMs"], frame["gpuMs"])
        if frame["gpuMs"] >= 1000 / 60:
            sample["overBudget"] += 1
        if frame["gpuMs"] > 100:
            sample["longFrames"] += 1

    groups = {"noOverBudgetFrame": [], "overBudgetFrames": [], "longFrames": [], "noFrames": []}
    buckets = {"otherBelowHalf": [], "otherAtLeastHalf": []}
    for index, sample in enumerate(engines):
        if not relevant(index) or not sample["valid"]:
            continue
        insertion = bisect.bisect_left(nvidia_qpcs, sample["qpc"])
        nearest = min(
            range(max(0, insertion - 1), min(len(nvidia), insertion + 1)),
            key=lambda n: abs(nvidia[n]["qpc"] - sample["qpc"]),
        )
        sample["nvidia"] = nvidia[nearest]
        sample["clockAlignmentMs"] = 1000 * abs(nvidia_qpcs[nearest] - sample["qpc"]) / frequency
        if not sample["frames"]:
            groups["noFrames"].append(sample)
        elif sample["longFrames"]:
            groups["longFrames"].append(sample)
        elif sample["overBudget"]:
            groups["overBudgetFrames"].append(sample)
        else:
            groups["noOverBudgetFrame"].append(sample)
        buckets["otherAtLeastHalf" if sample["other"] >= 50 else "otherBelowHalf"].append(sample)

    def report(group):
        if not group:
            return {"samples": 0}
        owners = {}
        for sample in group:
            for owner in sample["owners"]:
                pid = owner["pid"]
                entry = owners.setdefault(pid, {"name": owner["name"], "samples": 0, "max3d": 0})
                entry["samples"] += 1
                entry["max3d"] = round(max(entry["max3d"], owner["utilization"]), 3)
        return {
            "samples": len(group),
            "frames": sum(sample["frames"] for sample in group),
            "samplesWithoutFrame": sum(sample["frames"] == 0 for sample in group),
            "samplesOverBudget": sum(sample["overBudget"] > 0 for sample in group),
            "overBudgetFrames": sum(sample["overBudget"] for sample in group),
            "longFrames": sum(sample["longFrames"] for sample in group),
            "maxGpuMs": round(max(sample["maxGpuMs"] for sample in group), 3),
            "fixture3dPercent": summary([sample["fixture"] for sample in group]),
            "other3dPercent": summary([sample["other"] for sample in group]),
            "otherProcesses": owners,
            "graphicsClockMHz": summary([sample["nvidia"]["clockMHz"] for sample in group]),
            "memoryClockMHz": summary([sample["nvidia"]["memoryClockMHz"] for sample in group]),
            "temperatureC": summary([sample["nvidia"]["temperatureC"] for sample in group]),
            "powerWatts": summary([sample["nvidia"]["powerWatts"] for sample in group]),
            "adapterUtilizationPercent": summary([sample["nvidia"]["utilization"] for sample in group]),
            "powerStates": dict(collections.Counter(sample["nvidia"]["state"] for sample in group)),
            "hardwareSlowdownSamples": sum(sample["nvidia"]["hardwareSlowdown"] == "Active" for sample in group),
            "thermalFlagSamples": sum(
                sample["nvidia"]["softwareThermal"] == "Active" or sample["nvidia"]["hardwareThermal"] == "Active"
                for sample in group
            ),
            "powerCapSamples": sum(sample["nvidia"]["powerCap"] == "Active" for sample in group),
            "powerBrakeSamples": sum(sample["nvidia"]["powerBrake"] == "Active" for sample in group),
            "maxClockAlignmentMs": round(max(sample["clockAlignmentMs"] for sample in group), 3),
        }

    return {
        "fixturePid": header["process_id"],
        "advancingFrames": advancing,
        "validGpuIntervals": len(frames),
        "framesBeforeOrAfterEngineSamples": without_sample,
        "framesWithInvalidEngineSample": invalid_engine_sample,
        "windowsSamples": len(engines),
        "invalidWindowsSamples": sum(not sample["valid"] for i, sample in enumerate(engines) if relevant(i)),
        "nvidiaSamples": len(nvidia),
        "groupsByFrameTime": {name: report(group) for name, group in groups.items()},
        "groupsByOther3dLoad": {name: report(group) for name, group in buckets.items()},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("case", type=Path)
    parser.add_argument("engine_samples", type=Path)
    parser.add_argument("nvidia_samples", type=Path)
    config = parser.parse_args()
    print(json.dumps(analyze(config.trace, config.case, config.engine_samples, config.nvidia_samples), indent=2))


if __name__ == "__main__":
    main()
