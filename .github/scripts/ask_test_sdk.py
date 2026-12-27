"""Questions a consumer asks the installed llmlint-test-sdk, answered by the llmlint-test it finds.

release-llmlint-test.yml runs this with the published wheel installed, and
llmlint-test/tests/sdks-packaging with the one it built. Exits non-zero where an answer is not
llmlint-test's.
"""

import asyncio
import tempfile
from pathlib import Path

from llmlint_test_sdk import LlmlintTestError, test_suite, test_suites


async def main() -> None:
    """Ask for the suite runs of a history nothing is in, and for one that is not there."""
    with tempfile.TemporaryDirectory() as folder:
        nowhere = Path(folder) / "history"
        suites = await test_suites(dir=nowhere, discovery=[])
        if (suites.rows, suites.total) != ([], 0):
            raise SystemExit(
                f"ask_test_sdk: an empty history gave {suites.total} suite runs: {suites.rows}"
            )
        try:
            await test_suite("none", dir=nowhere, discovery=[])
        except LlmlintTestError as refused:
            if refused.exit_code != 2:
                raise
        else:
            raise SystemExit("ask_test_sdk: a suite run that is not there was given")
    print("llmlint-test-sdk answered with the llmlint-test it found")


asyncio.run(main())
