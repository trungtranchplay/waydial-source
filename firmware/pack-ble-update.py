#!/usr/bin/env python3
"""Package the compiled WayDial app image for authenticated BLE OTA."""
import argparse
import hashlib
import struct
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("--key", type=Path, default=root / ".ota/ota-signing.pem")
parser.add_argument("image", nargs="?", type=Path, default=root / "WayDialBLE.app.bin")
parser.add_argument("output", nargs="?", type=Path, default=root / "WayDialBLE.mnav")
args = parser.parse_args()

image = args.image.read_bytes()
if not 4096 <= len(image) <= 0x300000 or image[0] != 0xE9:
    raise SystemExit("Expected an ESP32 application image that fits the 3 MB OTA slot")
manifest = b"MNV1" + struct.pack("<I", len(image)) + hashlib.sha256(image).digest()
der = subprocess.run(
    ["openssl", "dgst", "-sha256", "-sign", str(args.key)], input=manifest, capture_output=True, check=True,
).stdout

# OpenSSL emits ASN.1 ECDSA integers. The BLE package uses the standardized fixed-width R || S encoding.
if len(der) < 8 or der[0] != 0x30 or der[1] != len(der) - 2:
    raise SystemExit("Unexpected ECDSA encoding")
integers = []
offset = 2
for _ in range(2):
    if der[offset] != 0x02:
        raise SystemExit("Invalid ECDSA integer")
    size = der[offset + 1]
    value = int.from_bytes(der[offset + 2:offset + 2 + size], "big")
    integers.append(value.to_bytes(32, "big"))
    offset += 2 + size
if offset != len(der):
    raise SystemExit("Invalid ECDSA sequence")
args.output.write_bytes(manifest + b"".join(integers) + image)
print(f"{args.output} ({len(image)} firmware bytes)")
