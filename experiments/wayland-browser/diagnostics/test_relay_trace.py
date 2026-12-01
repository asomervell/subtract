import io
import unittest
from contextlib import redirect_stdout

from relay_trace import FrameObserver, trace_forwarded_frames


UPGRADE = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n"


def ws(payload, opcode=2, final=True):
    first = opcode | (0x80 if final else 0)
    size = len(payload)
    if size < 126:
        length = bytes([size])
    elif size <= 65535:
        length = b"\x7e" + size.to_bytes(2, "big")
    else:
        length = b"\x7f" + size.to_bytes(8, "big")
    return bytes([first]) + length + payload


def traced(frame, payload_bytes=0, magic=b"SRT2"):
    return magic + bytes(28 + payload_bytes) + frame.to_bytes(8, "big")


class RelayTraceTest(unittest.TestCase):
    def test_split_and_coalesced_websocket_bytes(self):
        stream = (UPGRADE + ws(traced(10)) + ws(traced(11, 160, b"SRT1"))
                  + ws(traced(12, 68_000)) + ws(traced(13)))
        for chunk_size in (1, 3, 17, 65536, len(stream)):
            with self.subTest(chunk_size=chunk_size):
                trace = FrameObserver()
                ids = [frame for offset in range(0, len(stream), chunk_size)
                       for frame in trace.feed(stream[offset : offset + chunk_size])]
                self.assertEqual(ids, [10, 11, 12, 13])

    def test_non_trace_control_and_fragmented_frames_are_skipped(self):
        payload = traced(2, 9)
        stream = (UPGRADE + ws(b"text", opcode=1) + ws(b"", opcode=10)
                  + ws(traced(1, magic=b"SRG2")) + ws(payload[:20], final=False)
                  + ws(b"ping", opcode=9) + ws(payload[20:], opcode=0)
                  + ws(traced(0)) + ws(traced(3)))
        self.assertEqual(FrameObserver().feed(stream), [3])

    def test_regular_http_malformed_and_oversize_stop_observation(self):
        for prefix in (
            b"HTTP/1.1 200 OK\r\n\r\n",
            UPGRADE + b"\x82\x80",  # A masked downstream frame.
            UPGRADE + b"\x82\x7f" + (1 << 40).to_bytes(8, "big"),
            b"HTTP/1.1 101 " + b"a" * (16 * 1024),
        ):
            with self.subTest(prefix=prefix[:25]):
                trace = FrameObserver()
                self.assertEqual(trace.feed(prefix), [])
                self.assertEqual(trace.feed(UPGRADE + ws(traced(3))), [])

    def test_completion_timing_includes_socket_pressure_on_earlier_chunks(self):
        trace = FrameObserver()
        first = ws(traced(7, 500))
        output = io.StringIO()
        with redirect_stdout(output):
            trace_forwarded_frames(trace, UPGRADE, 0, 100_000, "one")
            trace_forwarded_frames(trace, first[:-5], 1_000_000, 9_000_000, "one")
            trace_forwarded_frames(trace, first[-5:], 10_000_000, 11_000_000, "one")
            trace_forwarded_frames(trace, ws(traced(8)) + ws(traced(9)), 12_000_000, 12_100_000, "one")
        self.assertEqual(output.getvalue().splitlines(), [
            "wayland_trace_relay frame=7 read_ms=10.000 write_ms=11.000 max_write_ms=8.000 connection=one",
            "wayland_trace_relay frame=8 read_ms=12.000 write_ms=12.100 max_write_ms=0.100 connection=one",
            "wayland_trace_relay frame=9 read_ms=12.000 write_ms=12.100 max_write_ms=0.100 connection=one",
        ])
