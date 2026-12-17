"""Start an isolated X11 display for a recording."""
import os
import select
import subprocess


def start_display(env, width, height):
    read_fd, write_fd = os.pipe()
    proc = None
    try:
        proc = subprocess.Popen(
            ["Xvfb", "-displayfd", str(write_fd), "-screen", "0", f"{width}x{height}x24"],
            pass_fds=(write_fd,),
            stdout=subprocess.DEVNULL,
        )
        os.close(write_fd)
        write_fd = None
        ready, _, _ = select.select([read_fd], [], [], 8)
        display = os.read(read_fd, 32).strip() if ready else b""
        if not display.isdigit():
            raise RuntimeError("Xvfb did not report a ready display")
        env["DISPLAY"] = f":{display.decode()}"
        return proc
    except BaseException:
        if proc is not None:
            proc.terminate()
            proc.wait(timeout=5)
        raise
    finally:
        os.close(read_fd)
        if write_fd is not None:
            os.close(write_fd)
