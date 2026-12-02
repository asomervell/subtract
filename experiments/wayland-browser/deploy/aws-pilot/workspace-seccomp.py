#!/usr/bin/env python3
"""Emit the workspace ARM64 seccomp profile from its Docker profile."""

import json
from pathlib import Path
import sys


def applies_on_arm64_without_caps(rule):
    included = rule.get("includes", {})
    excluded = rule.get("excludes", {})
    return (
        not included.get("caps")
        and "arm64" in included.get("arches", ["arm64"])
        and "arm64" not in excluded.get("arches", [])
    )


def main():
    default_source = Path(__file__).resolve().parent.parent / "chromium-seccomp.json"
    source = Path(sys.argv[1]) if len(sys.argv) == 2 else default_source
    if len(sys.argv) > 2:
        raise SystemExit(f"Usage: {sys.argv[0]} [DOCKER_SECCOMP_PROFILE]")

    docker_profile = json.loads(source.read_text())
    docker_rule_keys = {"includes", "excludes", "comment"}
    syscalls = [
        {key: value for key, value in rule.items() if key not in docker_rule_keys}
        for rule in docker_profile["syscalls"]
        if applies_on_arm64_without_caps(rule)
    ]
    profile = {
        "defaultAction": docker_profile["defaultAction"],
        "defaultErrnoRet": docker_profile["defaultErrnoRet"],
        "architectures": ["SCMP_ARCH_AARCH64"],
        "syscalls": syscalls,
    }
    print(json.dumps(profile, indent=2))


if __name__ == "__main__":
    main()
