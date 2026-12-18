"""Library mounts for running an installed viz executable in Linux bubblewrap."""
from pathlib import Path
import re
import subprocess

SYSTEM_LIBRARIES = ("/lib", "/lib64", "/usr/lib", "/usr/lib64")
TRACED = re.compile(r"(/\S+) \(0x[0-9a-f]+\)$", re.M)


def library_mounts(binary, without_llvm=False):
    """Host paths to mount read-only at the same place in the sandbox.

    By default these are the system library directories. Without LLVM they
    are only the files the dynamic loader maps when the executable starts,
    minus libLLVM, which models a system with no LLVM installed: an
    executable that records libLLVM as a load-time dependency cannot start.
    """
    if not without_llvm:
        return [directory for directory in SYSTEM_LIBRARIES if Path(directory).is_dir()]
    # With this variable set, the glibc loader lists the libraries it mapped
    # and exits before the executable's own code runs.
    trace = subprocess.run([str(binary)], env={"LD_TRACE_LOADED_OBJECTS": "1"},
                           capture_output=True, text=True, timeout=30, check=True)
    paths = TRACED.findall(trace.stdout)
    if not paths or "not found" in trace.stdout:
        raise RuntimeError(f"Cannot list the load-time libraries of {binary}:\n{trace.stdout}")
    return [path for path in paths if not Path(path).name.startswith("libLLVM")]
