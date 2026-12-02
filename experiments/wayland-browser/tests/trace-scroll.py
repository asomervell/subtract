#!/usr/bin/env python3
"""Join a Linux compositor trace and its matching native scroll trace."""

import argparse
import sys
from bisect import bisect_right
from collections import Counter, defaultdict
from math import ceil
from pathlib import Path
from statistics import median


PAUSE_MS = 300


def read_events(path):
    events = defaultdict(list)
    malformed = 0
    for line in path.read_text(errors="replace").splitlines():
        parts = line.split()
        for index, event in enumerate(parts[:2]):
            if event.startswith(("wayland_trace_", "wayland_scroll_")):
                fields = parts[index + 1:]
                if fields and all("=" in field for field in fields):
                    events[event].append(dict(field.split("=", 1) for field in fields))
                else:
                    malformed += 1
                break
    if malformed:
        print(f"{path.name}: skipped {malformed} malformed trace record(s)", file=sys.stderr)
    return events


def bursts(inputs):
    bounds = []
    for event in inputs:
        at = float(event["at_ms"])
        if not bounds or at - bounds[-1][1] >= PAUSE_MS:
            bounds.append([at, at])
        else:
            bounds[-1][1] = at
    return [(start, end) for start, end in bounds if end > start]


def output(label, values):
    if values:
        values = sorted(values)
        p95 = values[ceil(len(values) * .95) - 1]
        print(f"{label}: median {median(values):.2f} ms, p95 {p95:.2f} ms, "
              f"max {values[-1]:.2f} ms (n={len(values)})")


def elapsed(event, end, start):
    if event.get(end, "none") != "none" and event.get(start, "none") != "none":
        return float(event[end]) - float(event[start])
    return None


def report(server, mac, relay):
    wheel = mac["wayland_scroll_input"]
    if not wheel:
        raise ValueError("the Mac trace contains no scroll gestures")
    window, _ = Counter(event["window"] for event in wheel).most_common(1)[0]
    wheel = [row for row in wheel if row["window"] == window]
    active = bursts(wheel)
    starts = [start for start, _ in active]

    def gesture(at):
        index = bisect_right(starts, at) - 1
        return index if index >= 0 and at <= active[index][1] else None

    frames = {row["frame"]: row for row in mac["wayland_trace_client_frame"]
              if row["window"] == window and row["popup"] == "false" and int(row["regions"])}
    sends = [row for row in server["wayland_trace_send"] if row["frame"] in frames]
    connections = {row["connection"] for row in sends}
    if len(connections) != 1:
        raise ValueError("expected one matching traced connection; use the server log for this run")
    connection = connections.pop()
    captures = {row["frame"]: row for row in server["wayland_trace_capture"]}
    candidates = {row["frame"]: row for row in server["wayland_trace_candidate"]
                  if row["connection"] == connection}
    encodes = {row["frame"]: row for row in server["wayland_trace_encode"]}
    sends = {row["frame"]: row for row in sends}
    joined = [(row, captures[key], encodes[key], sends[key]) for key, row in frames.items()
              if key in captures and key in encodes and key in sends]
    joined.sort(key=lambda item: float(item[0]["received_ms"]))
    matched = [(client, capture, encode, send) for client, capture, encode, send in joined
               if gesture(float(client["received_ms"])) is not None]
    if not matched:
        raise ValueError("no traced frames matched during active wheel gestures")

    dimensions = Counter((row["width"], row["height"], row["scale"]) for row, *_ in matched)
    description = ", ".join(f"{w}×{h} at {scale}× ({count} frames)"
                            for (w, h, scale), count in dimensions.items())
    seconds = sum(end - start for start, end in active) / 1000
    print(f"Window {window}, {description}, {seconds:.2f}s of active scrolling")
    linux_inputs = [row for row in server["wayland_trace_input"]
                    if row["connection"] == connection and row["window"] == window]
    output("Linux receive to Wayland seat dispatch",
           [elapsed(row, "dispatch_ms", "received_ms") for row in linux_inputs])
    app = [candidates[row["frame"]] for row, *_ in matched if row["frame"] in candidates]
    output("Last flushed wheel input to candidate app commit",
           [elapsed(row, "candidate_commit_ms", "input_flush_ms") for row in app])
    commit_waits = [elapsed(capture, "paint_start_ms", "latest_commit_ms")
                    for _, capture, _, _ in matched]
    output("Wayland commit to paint start", [wait for wait in commit_waits if wait is not None])
    for label, index, field in [
        ("Linux paint/copy", 1, "paint_ms"), ("Wait for encoder", 2, "queue_ms"),
        ("Tile diff and compression", 2, "encode_ms"), ("Encoded frame wait for send", 3, "encoded_to_packet_ms"),
        ("WebSocket serialization", 3, "packetize_ms"), ("Socket send completion", 3, "socket_send_ms"),
        ("Mac decode queue", 0, "decode_queue_ms"), ("Mac decode", 0, "decode_ms"),
        ("Mac upload", 0, "upload_ms"),
    ]:
        output(label, [float(item[index][field]) for item in matched])

    outbound = [float(send["send_start_ms"]) - float(client["received_ms"])
                for client, _, _, send in joined]
    sent_input = {row["input"]: float(row["send_started_ms"])
                  for row in mac["wayland_trace_client_input"] if row["window"] == window}
    inbound = [float(row["received_ms"]) - sent_input[row["input"]]
               for row in linux_inputs if row["input"] in sent_input]
    if inbound and max(outbound) <= min(inbound):
        low, high = max(outbound), min(inbound)
        delays = sorted(float(client["received_ms"]) - float(send["send_start_ms"])
                        for client, _, _, send in matched)
        p95_outbound = delays[ceil(.95 * len(delays)) - 1]
        print(f"Send start to Mac receipt, p95 bounded at {p95_outbound + low:.2f}–"
              f"{p95_outbound + high:.2f} ms (includes socket and receive wait)")

    gaps = []
    for old, new in zip(joined, joined[1:]):
        previous_at, current_at = [float(item[0]["received_ms"]) for item in (old, new)]
        if gesture(current_at) is None or gesture(previous_at) != gesture(current_at):
            continue
        receive_gap = current_at - previous_at
        send_gap = float(new[3]["send_start_ms"]) - float(old[3]["send_start_ms"])
        previous_commit, current_commit = [item[1]["latest_commit_ms"] for item in (old, new)]
        commit_gap = (float(current_commit) - float(previous_commit)
                      if "none" not in (previous_commit, current_commit) else None)
        gaps.append((receive_gap, send_gap, commit_gap, new[0]["frame"], new[3]["bytes"]))
    output("Frame arrival gaps", [row[0] for row in gaps])
    output("Arrival gap minus server send-start gap", [row[0] - row[1] for row in gaps])
    for receive, send, commit, frame, size in sorted(gaps, key=lambda row: row[0], reverse=True)[:5]:
        where = "unknown" if commit is None else f"{commit:.1f} ms"
        print(f"Frame {frame}: arrival gap {receive:.1f} ms, send-start gap {send:.1f} ms, "
              f"Wayland commit gap {where}, {size} bytes")
    if relay is not None:
        report_hops(joined, gesture, relay, mac["wayland_trace_mac_relay"])


def relay_frames(events, frames):
    matched = [row for row in events if row["frame"] in frames]
    if len({row["connection"] for row in matched}) != 1:
        raise ValueError("expected one matching connection in each relay log")
    return {row["frame"]: row for row in matched}


def report_hops(joined, gesture, build_events, mac_events):
    ids = {row["frame"] for row, *_ in joined}
    build = relay_frames(build_events, ids)
    mac = relay_frames(mac_events, ids)
    previous = None
    pairs = []
    writes = ([], [])
    for client, _, _, sent in joined:
        frame = client["frame"]
        received = float(client["received_ms"])
        burst = gesture(received)
        if burst is None or frame not in build or frame not in mac:
            previous = None
            continue
        on_build, on_mac = build[frame], mac[frame]
        stages = [float(sent["send_start_ms"]), float(sent["send_return_ms"]), float(on_build["read_ms"]),
                  float(on_build["write_ms"]), float(on_mac["read_ms"]),
                  float(on_mac["write_ms"]), received]
        for group, row in zip(writes, (on_build, on_mac)):
            group.append(float(row["max_write_ms"]))
        if previous is not None and previous[0] == burst:
            spacing = [now - then for now, then in zip(stages, previous[1])]
            pairs.append((spacing[-1], frame, spacing, int(sent["bytes"])))
        previous = (burst, stages)
    if not pairs:
        raise ValueError("no consecutive active frames matched both relay logs")

    hops = ["Linux socket write", "Linux socket to build relay", "Build relay read to write", "Tailscale socket hop",
            "M5 relay read to write", "M5 loopback to native WebSocket read"]
    print(f"\nRelay comparison across {len(pairs)} fully matched frame gaps")
    for name, values in zip(("Build relay", "M5 relay"), writes):
        output(f"{name} longest chunk write per frame", values)
    for index, hop in enumerate(hops):
        output(f"Gap added at {hop}", [row[2][index + 1] - row[2][index] for row in pairs])
    for arrival, frame, spacing, size in sorted(pairs, reverse=True)[:5]:
        print(f"Frame {frame}: arrival gap {arrival:.1f} ms, {size} bytes")
        print("  " + ", ".join(f"{name} {value:.1f} ms" for name, value in zip(
            ("Linux send start", "Linux send return", "build read", "build write", "M5 read", "M5 write", "native read"),
            spacing)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("linux_log", type=Path)
    parser.add_argument("mac_log", type=Path)
    parser.add_argument("--relay-log", type=Path, help="build Mac relay log")
    args = parser.parse_args()
    try:
        relay = read_events(args.relay_log)["wayland_trace_relay"] if args.relay_log else None
        report(read_events(args.linux_log), read_events(args.mac_log), relay)
    except (KeyError, ValueError) as error:
        parser.exit(1, f"{error}\n")
