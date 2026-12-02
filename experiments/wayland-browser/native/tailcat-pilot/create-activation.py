#!/usr/bin/env python3
"""Write a device-bound workspace activation to a new private file."""

import argparse
import base64
import json
import os
import re
import tempfile
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("address", type=Path, help="Tailcat server address file")
    parser.add_argument("device_code", help="Public Tailcat device key")
    parser.add_argument("workspace", help="New workspace identifier")
    parser.add_argument("output", type=Path, help="New activation file")
    args = parser.parse_args()

    address = args.address.read_text().strip()
    if not re.fullmatch(r"tc[A-Za-z0-9_-]+", address):
        parser.error("expected a Tailcat server address")
    if not re.fullmatch(r"nodekey:[0-9a-f]{64}", args.device_code) or args.device_code.endswith("0" * 64):
        parser.error("expected a public Tailcat device key")
    if not re.fullmatch(r"member-[0-9a-f]{32}", args.workspace):
        parser.error("expected a new workspace identifier")

    payload = json.dumps(
        {"address": address, "client_public_key": args.device_code, "workspace": args.workspace},
        separators=(",", ":"),
    )
    encoded = base64.urlsafe_b64encode(payload.encode()).rstrip(b"=")
    if len(encoded) > 4096:
        parser.error("activation exceeds the supported length")

    with tempfile.NamedTemporaryFile(dir=args.output.parent) as scratch:
        scratch.write(b"swp2_" + encoded + b"\n")
        scratch.flush()
        os.link(scratch.name, args.output)


if __name__ == "__main__":
    main()
