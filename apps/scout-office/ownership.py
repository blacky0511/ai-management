"""Nonsecret process ownership metadata for scoped synchronous tests."""
import os
import sys
import time


def process_created(pid):
    if sys.platform=='win32':
        import ctypes
        from ctypes import wintypes
        kernel=ctypes.WinDLL('kernel32',use_last_error=True)
        kernel.OpenProcess.argtypes=[wintypes.DWORD,wintypes.BOOL,wintypes.DWORD]
        kernel.OpenProcess.restype=wintypes.HANDLE
        kernel.GetProcessTimes.argtypes=[wintypes.HANDLE,ctypes.POINTER(wintypes.FILETIME),ctypes.POINTER(wintypes.FILETIME),ctypes.POINTER(wintypes.FILETIME),ctypes.POINTER(wintypes.FILETIME)]
        kernel.CloseHandle.argtypes=[wintypes.HANDLE]
        handle=kernel.OpenProcess(0x1000,False,pid)
        if not handle:
            raise RuntimeError('cannot verify owned process creation time')
        try:
            times=[wintypes.FILETIME() for _ in range(4)]
            if not kernel.GetProcessTimes(handle,*[ctypes.byref(x) for x in times]):
                raise RuntimeError('process creation query failed')
            value=(times[0].dwHighDateTime<<32)|times[0].dwLowDateTime
            return str(value)
        finally:
            kernel.CloseHandle(handle)
    from pathlib import Path
    stat=Path('/proc')/str(pid)/'stat'
    if stat.exists():
        return stat.read_text().split(') ',1)[1].split()[19]
    raise RuntimeError('process creation verification not supported on this host')
