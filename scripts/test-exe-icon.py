"""Verify the Windows release icon resource group without executing the binary."""
import ctypes as ct
from pathlib import Path
import struct
import sys


def check_icon(exe):
    ico = (Path(__file__).resolve().parents[1] / "assets/ilmek.ico").read_bytes()
    api = ct.WinDLL("kernel32", use_last_error=True)
    for name in ("LoadLibraryExW", "FindResourceW", "LoadResource", "LockResource"):
        getattr(api, name).restype = ct.c_void_p
    # LOAD_LIBRARY_AS_DATAFILE keeps the check independent of application startup.
    handle = ct.c_void_p(api.LoadLibraryExW(str(exe.resolve()), None, 2))
    if not handle:
        raise ct.WinError(ct.get_last_error())

    def resource(kind, number):
        info = ct.c_void_p(api.FindResourceW(handle, number, kind))
        if not info:
            raise ct.WinError(ct.get_last_error())
        size = api.SizeofResource(handle, info)
        data = api.LockResource(ct.c_void_p(api.LoadResource(handle, info)))
        if not data or size <= 0:
            raise ValueError(f"Empty icon resource {number}")
        return ct.string_at(data, size)

    try:
        group = resource(14, 1)  # RT_GROUP_ICON
        count = struct.unpack_from("<H", ico, 4)[0]
        if not count or group[:6] != ico[:6]:
            raise ValueError("Icon group does not match ilmek.ico")
        for i in range(count):
            entry = 6 + 16 * i
            slot = 6 + 14 * i
            size, offset = struct.unpack_from("<II", ico, entry + 8)
            number = struct.unpack_from("<H", group, slot + 12)[0]
            if (group[slot:slot+12] != ico[entry:entry+12]
                    or resource(3, number) != ico[offset:offset+size]):
                raise ValueError(f"{exe} has a stale {ico[entry] or 256}px icon")
        print(f"{exe} matches all {count} frames in ilmek.ico")
    finally:
        api.FreeLibrary(handle)


if __name__ == "__main__":
    check_icon(Path(sys.argv[1]))
