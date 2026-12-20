"""Optional Windows Graphics Capture of the owned native editor fixture, including GPU layers."""
import ctypes
from ctypes import wintypes
import sys

from windows_capture import WindowsCapture

pid = int(sys.argv[1])
user = ctypes.windll.user32
windows = []
user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user.IsWindowVisible.argtypes = [wintypes.HWND]
user.GetClientRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]


@ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
def owned(hwnd, _):
    owner = wintypes.DWORD()
    user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    rect = wintypes.RECT()
    if owner.value == pid and user.IsWindowVisible(hwnd) and user.GetClientRect(hwnd, ctypes.byref(rect)):
        windows.append((rect.right * rect.bottom, hwnd))
    return True


user.EnumWindows(owned, 0)
assert windows, "Missing MapGyver fixture"
capture = WindowsCapture(cursor_capture=False, window_hwnd=max(windows)[1])


@capture.event
def on_frame_arrived(frame, control):
    frame.save_as_image(sys.argv[2])
    control.stop()


@capture.event
def on_closed():
    pass


capture.start()
