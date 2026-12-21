"""Send a real Windows CTRL_C_EVENT to the console owned by <pid>.

Run as a separate short-lived process: it detaches from its own console, attaches to the
target process's console, disables Ctrl+C for itself only, then calls
GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) so every process on that console (the target
httpx-server.exe) receives a genuine console control event. Not a Force kill.
"""
import ctypes
import sys
import time

pid = int(sys.argv[1])
k = ctypes.windll.kernel32
k.FreeConsole()
if not k.AttachConsole(pid):
    print(f"ATTACH_FAILED pid={pid} err={ctypes.GetLastError()}", flush=True)
    sys.exit(2)
# Ignore Ctrl+C in this helper itself; only the target should react gracefully.
k.SetConsoleCtrlHandler(None, True)
time.sleep(0.15)
ok = k.GenerateConsoleCtrlEvent(0, 0)  # CTRL_C_EVENT = 0, process group 0 = all on console
print(f"GENERATE_CTRL_C ok={bool(ok)} err={ctypes.GetLastError()} target_pid={pid}", flush=True)
time.sleep(0.2)
sys.exit(0 if ok else 3)