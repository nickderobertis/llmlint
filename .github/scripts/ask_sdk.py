"""Questions a consumer asks the installed llmlint-sdk, answered by the llmlint it finds.

release.yml runs this with the published wheel installed, and tests/sdks-packaging with the one it
built. Exits non-zero where an answer is not llmlint's.
"""

import asyncio
import tempfile
from pathlib import Path

from llmlint_sdk import LlmlintError, history_overview, history_run, rule_set

RULE = "version: 1\nrules:\n  - { name: small_functions, description: Functions are small. }\n"


async def main() -> None:
    """Ask for rules, for a history nothing is in, and for a run that is not there."""
    with tempfile.TemporaryDirectory() as folder:
        (Path(folder) / "llmlint.yml").write_text(RULE, encoding="utf-8")
        rules = (await rule_set(cwd=folder)).rules
        if [rule.name for rule in rules] != ["small_functions"]:
            raise SystemExit(f"ask_sdk: the folder's one rule is not {rules}")
        nowhere = Path(folder) / "history"
        overview = await history_overview(dir=nowhere, discovery=[])
        if overview.totals.runs != 0:
            raise SystemExit(f"ask_sdk: an empty history has no {overview.totals}")
        try:
            await history_run("none", dir=nowhere, discovery=[])
        except LlmlintError as refused:
            if refused.exit_code != 2:
                raise
        else:
            raise SystemExit("ask_sdk: a run that is not there was given")
    print("llmlint-sdk answered with the llmlint it found")


asyncio.run(main())
