"""Gate changes to the reviewed Linux dependency license set."""
import json
import re
import subprocess
import sys

meta = json.loads(subprocess.check_output([
    "cargo", "metadata", "--format-version=1", "--all-features", "--locked",
    "--filter-platform=x86_64-unknown-linux-gnu"
]))
accepted = {"OR", "AND", "WITH", "LLVM-exception", "MIT", "Zlib", "Unlicense",
            "BSD-2-Clause", "Apache-2.0", "ISC", "Unicode-3.0", "0BSD"}
for package in meta["packages"]:
    expression = package.get("license") or ""
    if not expression or set(re.findall(r"[\w.-]+", expression)) - accepted:
        sys.exit(f"review license: {package['name']} {expression}")
print(f"Checked {len(meta['packages'])} Linux package license declarations.")
