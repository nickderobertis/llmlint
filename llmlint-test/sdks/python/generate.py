"""Write `llmlint_test_sdk/_generated` from both tools' schemas, or check it with `--check`."""

import sys
from pathlib import Path

from sdk_tools.generate import generate

HERE = Path(__file__).parent

if __name__ == "__main__":
    sys.exit(
        generate(
            HERE.parent / "documents.json",
            HERE / "llmlint_test_sdk",
            "bun tools/python/uv.mjs run python llmlint-test/sdks/python/generate.py",
            sys.argv[1:],
        )
    )
