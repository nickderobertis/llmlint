"""A program for an SDK's own tests to run in its tool's place: a command on every platform.

It notes its arguments in the file `STAND_IN_ASKED` names, then prints the file `STAND_IN_ANSWER`
names, or refuses with the words of `STAND_IN_REFUSAL`, or waits to be ended, adding to the first
file with the suffix `.alive` for as long as it runs.
"""

import json
import os
import sys
import time
from pathlib import Path


def main() -> None:
    """Do what the environment says."""
    asked = Path(os.environ["STAND_IN_ASKED"])
    asked.write_text(json.dumps(sys.argv[1:]), encoding="utf-8")
    if refusal := os.environ.get("STAND_IN_REFUSAL"):
        sys.exit(refusal)
    if answer := os.environ.get("STAND_IN_ANSWER"):
        sys.stdout.buffer.write(Path(answer).read_bytes())
    else:
        for _ in range(1200):
            with asked.with_suffix(".alive").open("a") as alive:
                alive.write(".")
            time.sleep(0.05)
