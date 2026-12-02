"""Observe frame completion on the cleartext side of the private relay."""


_HTTP_END = b"\r\n\r\n"
_UPGRADE_PREFIX = b"HTTP/1.1 101 "
_MAX_HTTP_BYTES = 16 * 1024
_MAX_FRAME_BYTES = 96 * 1024 * 1024
_TRACE_MAGIC = (b"SRT1", b"SRT2")
_REGION_HEADER_BYTES = 32
_TRACE_ID_BYTES = 8


class FrameObserver:
    """Read only framing and IDs from complete server-to-client WebSocket frames."""

    def __init__(self) -> None:
        self._status = bytearray()
        self._http_tail = b""
        self._http_length = 0
        self._upgraded = False
        self._disabled = False
        self._header = bytearray()
        self._header_bytes = 2
        self._fragmented = False
        self._remaining = 0
        self._length = 0
        self._traced = False
        self._magic = bytearray()
        self._footer = bytearray()
        self._max_write_ns = 0

    def feed(self, chunk: bytes) -> list[int]:
        """Return nonzero trace IDs in the order their final bytes are read."""
        if self._disabled or not chunk:
            return []

        cursor = 0
        if not self._upgraded:
            cursor = self._read_upgrade(chunk)
            if not self._upgraded:
                return []

        data = memoryview(chunk)
        frames = []
        while cursor < len(data) and not self._disabled:
            if not self._remaining:
                cursor = self._read_header(data, cursor)
                continue

            size = min(self._remaining, len(data) - cursor)
            if self._traced:
                self._observe_payload(data[cursor : cursor + size])
            self._remaining -= size
            cursor += size
            if self._traced and not self._remaining:
                frame = int.from_bytes(self._footer, "big")
                if frame:
                    frames.append(frame)
        return frames

    def _read_upgrade(self, chunk: bytes) -> int:
        limit = min(len(chunk), _MAX_HTTP_BYTES - self._http_length)
        cross = self._http_tail + chunk[: min(limit, 3)]
        split = cross.find(_HTTP_END)
        if split >= 0:
            consumed = split + len(_HTTP_END) - len(self._http_tail)
        else:
            end = chunk.find(_HTTP_END, 0, limit)
            consumed = end + len(_HTTP_END) if end >= 0 else 0

        used = consumed or limit
        needed = len(_UPGRADE_PREFIX) - len(self._status)
        self._status.extend(chunk[: min(used, needed)])
        self._http_length += used
        if not _UPGRADE_PREFIX.startswith(self._status):
            self._disabled = True
        elif consumed:
            self._upgraded = self._status == _UPGRADE_PREFIX
            self._disabled = not self._upgraded
            self._http_tail = b""
        elif self._http_length == _MAX_HTTP_BYTES:
            self._disabled = True
        else:
            self._http_tail = (self._http_tail + chunk[max(0, used - 3) : used])[-3:]
        return used

    def _read_header(self, data: memoryview, offset: int) -> int:
        size = min(self._header_bytes - len(self._header), len(data) - offset)
        self._header.extend(data[offset : offset + size])
        offset += size
        if len(self._header) < self._header_bytes:
            return offset

        if self._header_bytes == 2:
            marker = self._header[1] & 0x7F
            if marker == 126:
                self._header_bytes = 4
            elif marker == 127:
                self._header_bytes = 10
            if self._header_bytes > 2:
                return offset

        self._start_frame()
        self._header.clear()
        self._header_bytes = 2
        return offset

    def _start_frame(self) -> None:
        flags, marker = self._header[:2]
        opcode = flags & 0x0F
        fin = bool(flags & 0x80)
        length = marker if self._header_bytes == 2 else int.from_bytes(self._header[2:], "big")
        # Axum sends unmasked, uncompressed server frames on this connection.
        if flags & 0x70 or marker & 0x80 or length > _MAX_FRAME_BYTES:
            self._disabled = True
            return
        if opcode == 0 and self._fragmented:
            self._fragmented = not fin
        elif opcode in (1, 2) and not self._fragmented:
            self._fragmented = not fin
        elif opcode not in (9, 10) or not fin or length > 125:
            self._disabled = True
            return

        self._remaining = self._length = length
        self._traced = opcode == 2 and fin and length >= _REGION_HEADER_BYTES + _TRACE_ID_BYTES
        self._magic.clear()
        self._footer.clear()

    def _observe_payload(self, part: memoryview) -> None:
        start = self._length - self._remaining
        if start < len(_TRACE_MAGIC[0]):
            self._magic.extend(part[: len(_TRACE_MAGIC[0]) - start])
            if len(self._magic) == len(_TRACE_MAGIC[0]) and self._magic not in _TRACE_MAGIC:
                self._traced = False
                return

        footer_offset = self._length - _TRACE_ID_BYTES - start
        if footer_offset < len(part):
            self._footer.extend(part[max(0, footer_offset):])


def trace_forwarded_frames(
    observer: FrameObserver, chunk: bytes, read_ns: int, sent_ns: int, connection: str
) -> None:
    """Log relay timestamps after the original bytes have already been forwarded."""
    duration = sent_ns - read_ns
    observer._max_write_ns = max(observer._max_write_ns, duration)
    frames = observer.feed(chunk)
    for frame in frames:
        try:
            print(
                f"wayland_trace_relay frame={frame} read_ms={read_ns / 1e6:.3f} "
                f"write_ms={sent_ns / 1e6:.3f} max_write_ms={observer._max_write_ns / 1e6:.3f} "
                f"connection={connection}",
                flush=True,
            )
        except OSError:
            # Broken trace output must not take down the existing bridge.
            observer._disabled = True
            return
        # Another frame can complete or start in the same forwarded chunk.
        observer._max_write_ns = duration
    if frames and not (observer._remaining or observer._header):
        observer._max_write_ns = 0
