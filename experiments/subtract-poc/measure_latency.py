#!/usr/bin/env python3
"""Report native click submission and scroll samples without logging workspace content."""

import argparse
import json
import math
import re
from pathlib import Path


def percentile(samples, quantile):
    return round(sorted(samples)[math.ceil(quantile * len(samples)) - 1], 2) if samples else None


def report(samples):
    return {"count": len(samples), "p50_ms": percentile(samples, 0.50),
            "p95_ms": percentile(samples, 0.95), "max_ms": max(samples, default=None)}


def number(line, key):
    match = re.search(rf"\b{key}=([0-9]+(?:\.[0-9]+)?)\b", line)
    return float(match[1]) if match else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("--route", required=True, choices=("direct", "regional-derp"))
    parser.add_argument("--rtt", type=Path, help="One transport RTT in milliseconds per line")
    args = parser.parse_args()
    clicks = []
    scroll = []
    routes = {"direct": [], "regional-derp": []}
    with args.trace.open() as lines:
        for line in lines:
            if line.startswith("subtract_tailcat "):
                route = re.search(r"\broute=(direct|regional-derp)\b", line)
                latency = number(line, "rtt_ms")
                if route and latency is not None:
                    routes[route[1]].append(latency)
            if line.startswith("wayland_latency "):
                value = number(line, "click_to_present_ms")
                if value is not None:
                    clicks.append(value)
            if line.startswith("wayland_scroll_present ") and (number(line, "new_inputs") or 0) > 0:
                value = number(line, "submit_gap_ms")
                if value is not None:
                    scroll.append(value)
    result = {"route": args.route, "click_to_metal": report(clicks), "input_scroll_gap": report(scroll),
              "scroll_gaps_over_200ms": sum(value > 200 for value in scroll)}
    result["observed_tailcat_routes"] = {route: report(samples) for route, samples in routes.items() if samples}
    if args.rtt:
        samples = [float(line) for line in args.rtt.read_text().splitlines() if line.strip()]
        if not all(math.isfinite(value) and value >= 0 for value in samples):
            parser.error("RTT samples must be finite nonnegative numbers")
        result["transport_rtt"] = report(samples)
    route_confirmed = set(result["observed_tailcat_routes"]) == {args.route}
    passes = route_confirmed and len(clicks) >= 20 and result["click_to_metal"]["p95_ms"] <= 100
    result["click_target_met"] = passes
    print(json.dumps(result, indent=2))
    return 0 if passes else 1


if __name__ == "__main__":
    raise SystemExit(main())
