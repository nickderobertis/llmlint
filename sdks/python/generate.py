"""Write `llmlint_sdk/_generated` from llmlint's schema bundle, or check it with `--check`."""

import sys
from pathlib import Path

from sdk_tools.generate import generate

HERE = Path(__file__).parent

if __name__ == "__main__":
    sys.exit(
        generate(
            HERE.parent.parent / "tests/fixtures/document_schemas/bundle.json",
            HERE / "llmlint_sdk",
            "bun tools/python/uv.mjs run python sdks/python/generate.py",
            sys.argv[1:],
        )
    )
