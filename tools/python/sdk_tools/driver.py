"""Ask an SDK what a suite in another language asks, a line of JSON for each question.

`python -m sdk_tools.driver <package>` reads `{"function", "operands", "options"}` and answers
`{"document"}`, `{"refused", "exit_code"}` where the SDK raised its own error, or `{"failed"}`.
"""

from __future__ import annotations

import asyncio
import importlib
import sys
from collections.abc import Awaitable, Callable
from typing import Protocol, cast

from pydantic import BaseModel, ConfigDict, JsonValue


class Asked(BaseModel):
    """One question."""

    model_config = ConfigDict(extra="forbid")

    function: str
    operands: list[str | int]
    options: dict[str, JsonValue]


class Answered(BaseModel):
    """The document the SDK gave."""

    document: JsonValue


class Refused(BaseModel):
    """The SDK's own error."""

    refused: str
    exit_code: int | None


class Failed(BaseModel):
    """Anything else that went wrong, for the suite to hear of."""

    failed: str


class Sdk(Protocol):
    """What a suite needs of an SDK: its plugin entries, and a function for each question."""

    @property
    def DiscoveryPlugin(self) -> Callable[..., object]:  # noqa: N802 - the name of its class.
        """Makes one entry from its members."""
        ...

    def __getattr__(self, function: str) -> Callable[..., Awaitable[BaseModel]]:
        """The function that answers one question."""
        ...


async def answer(sdk: Sdk, asked: Asked) -> Answered | Refused | Failed:
    """What `sdk` says to `asked`."""
    options: dict[str, object] = dict(asked.options)
    try:
        match asked.options.get("discovery"):
            case [*plugins]:
                options["discovery"] = [_entry(sdk, plugin) for plugin in plugins]
        document = await getattr(sdk, asked.function)(*asked.operands, **options)
        return Answered(document=document.model_dump(mode="json", exclude_unset=True))
    except Exception as error:  # noqa: BLE001 - whatever it is, the suite is to hear of it.
        if hasattr(error, "exit_code"):
            return Refused.model_validate({"refused": str(error), "exit_code": error.exit_code})
        return Failed(failed=repr(error))


def _entry(sdk: Sdk, members: JsonValue) -> object:
    if not isinstance(members, dict):
        raise TypeError(f"{members!r} is no plugin entry")
    return sdk.DiscoveryPlugin(**members)


def main() -> None:
    """Answer each line of standard input."""
    # A module has whatever its file declares; asking it is what shows it is an SDK.
    sdk = cast("Sdk", importlib.import_module(sys.argv[1]))
    for line in sys.stdin:
        said = asyncio.run(answer(sdk, Asked.model_validate_json(line)))
        print(said.model_dump_json(), flush=True)


if __name__ == "__main__":
    main()
