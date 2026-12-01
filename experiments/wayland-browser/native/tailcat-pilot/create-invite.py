#!/usr/bin/env python3
"""Write a workspace invitation to a new private file."""

import argparse
import base64
import json
import os
import re
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("address", type=Path, help="Tailcat server address file")
    parser.add_argument("client", type=Path, help="Tailcat client private key file")
    parser.add_argument("output", type=Path, help="New invitation file")
    args = parser.parse_args()

    address = args.address.read_text().strip()
    client = json.loads(args.client.read_text()).get("Private")
    if not re.fullmatch(r"tc[A-Za-z0-9_-]+", address):
        parser.error("expected a Tailcat server address")
    if not isinstance(client, str) or not re.fullmatch(r"privkey:[0-9a-f]{64}", client):
        parser.error("expected a Tailcat client private key")

    payload = json.dumps({"address": address, "client_key": client}, separators=(",", ":"))
    encoded = base64.urlsafe_b64encode(payload.encode()).rstrip(b"=")
    if len(encoded) > 4096:
        parser.error("workspace key exceeds the supported length")

    fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as output:
        output.write(b"swp1_" + encoded + b"\n")


if __name__ == "__main__":
    main()
