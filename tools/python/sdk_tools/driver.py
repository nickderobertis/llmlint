"""Ask an SDK what a suite in another language asks, a line of JSON for each question.

`python -m sdk_tools.driver <package>` reads `{"function", "operands", "options"}` and answers
`{"document"}`, `{"refused", "exit_code"}` where the SDK raised its own error, or `{"failed"}`.
"""

from __future__ import annotations

import asyncio
import importlib
import json
import sys
from types import ModuleType

from pydantic import BaseModel, ConfigDict, JsonValue


class Asked(BaseModel):
    """One question."""

    model_config = ConfigDict(extra="forbid")

    function: str
    operands: list[str | int]
    options: dict[str, JsonValue]


async def answer(sdk: ModuleType, asked: Asked) -> dict[str, object]:
    """What `sdk` says to `asked`."""
    options: dict[str, object] = dict(asked.options)
    plugins = options.get("discovery")
    if isinstance(plugins, list):
        options["discovery"] = [sdk.DiscoveryPlugin(**plugin) for plugin in plugins]
    try:
        document = await getattr(sdk, asked.function)(*asked.operands, **options)
        return {"document": document.model_dump(mode="json", exclude_unset=True)}
    except Exception as error:  # noqa: BLE001 - whatever it is, the suite is to hear of it.
        if hasattr(error, "exit_code"):
            return {"refused": str(error), "exit_code": error.exit_code}
        return {"failed": repr(error)}


def main() -> None:
    """Answer each line of standard input."""
    sdk = importlib.import_module(sys.argv[1])
    for line in sys.stdin:
        said = asyncio.run(answer(sdk, Asked.model_validate_json(line)))
        print(json.dumps(said), flush=True)


if __name__ == "__main__":
    main()
