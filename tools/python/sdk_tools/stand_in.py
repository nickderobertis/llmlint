"""A program for an SDK's own tests to run in its tool's place: a command on every platform.

It notes its arguments in the file `STAND_IN_ASKED` names, then prints the file `STAND_IN_ANSWER`
names, or refuses with the words of `STAND_IN_REFUSAL`, or waits to be ended.
"""

import json
import os
import sys
import time
from pathlib import Path


def main() -> None:
    """Do what the environment says."""
    Path(os.environ["STAND_IN_ASKED"]).write_text(json.dumps(sys.argv[1:]), encoding="utf-8")
    if refusal := os.environ.get("STAND_IN_REFUSAL"):
        sys.exit(refusal)
    if answer := os.environ.get("STAND_IN_ANSWER"):
        sys.stdout.buffer.write(Path(answer).read_bytes())
    else:
        time.sleep(60)
