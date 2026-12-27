"""Generate a Python SDK's documents from its tool's schema bundle.

A keyword or a shape this does not know stops the generation rather than go unchecked.
"""

from __future__ import annotations

import json
import keyword
import re
import sys
import textwrap
from collections.abc import Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast

type Schema = Mapping[str, object]

PROGRAM = Path(__file__).with_name("program.py")
SCALARS = {"string": "str", "integer": "int", "number": "float", "boolean": "bool", "null": "None"}
SAID = {"$schema", "title", "description", "format", "default", "examples"}
"""Keywords that hold a value to nothing: words for a person, and the widths of whole numbers."""


class NotGenerated(Exception):
    """What of a bundle cannot be written as Python, and where."""


def _schema(value: object, at: str) -> Schema:
    if not isinstance(value, dict):
        raise NotGenerated(f"{at} is no schema")
    return cast("Schema", value)  # JSON's objects have text for names.


def _schemas(value: object, at: str) -> dict[str, Schema]:
    return {name: _schema(each, f"{at}.{name}") for name, each in _schema(value, at).items()}


def _branches(value: object, at: str) -> list[Schema]:
    if not isinstance(value, list):
        raise NotGenerated(f"{at} is no list of schemas")
    return [_schema(each, f"{at}[{index}]") for index, each in enumerate(value)]


def _names(schema: Schema, at: str) -> list[str]:
    """The members `schema` requires."""
    match schema.get("required", []):
        case [*names] if all(isinstance(name, str) for name in names):
            return [str(name) for name in names]
        case _:
            raise NotGenerated(f"{at} requires what is no list of names")


def _only(schema: Schema, at: str, *known: str) -> None:
    unknown = sorted(schema.keys() - SAID - set(known))
    if unknown:
        raise NotGenerated(f"{at} has {', '.join(unknown)}, which the generator does not read")


@dataclass
class Module:
    """The generated module, each type below those it is made of."""

    definitions: Mapping[str, Schema]
    declared: list[str] = field(default_factory=list)
    names: set[str] = field(default_factory=set)

    def of(self, schema: Schema, at: str) -> str:
        """The Python type `schema` describes."""
        match schema:
            case {"x-llmlint-schema": _}:
                # Another tool's document, carried as that tool wrote it.
                return "dict[str, JsonValue]"
            case {"$ref": str(reference)}:
                _only(schema, at, "$ref")
                return self.named(reference.removeprefix("#/$defs/"))
            case {"const": bool() | str() | None as word}:
                _only(schema, at, "const", "type")
                return f"Literal[{word!r}]"
            case {"const": word}:
                _only(schema, at, "const", "type")
                return f"Annotated[Literal[{word!r}], BeforeValidator(no_boolean)]"
            case {"enum": [*words]}:
                _only(schema, at, "enum", "type")
                return f"Literal[{', '.join(map(repr, words))}]"
            case {"anyOf": branches} | {"oneOf": branches}:
                _only(schema, at, "anyOf", "oneOf")
                return self.either(_branches(branches, at), at)
            case {"type": [*kinds], **rest}:
                each = [{"type": kind} | ({} if kind == "null" else rest) for kind in kinds]
                return " | ".join(self.of(one, at) for one in each)
            case _:
                return self.one(schema, str(schema.get("type")), at)

    def one(self, schema: Schema, kind: str, at: str) -> str:
        """The Python type of a schema with the one `kind`."""
        match kind:
            case "array":
                _only(schema, at, "type", "items")
                items = schema.get("items", True)
                return f"list[{'JsonValue' if items is True else self.of(_schema(items, at), at)}]"
            case "object" if "patternProperties" in schema:
                _only(schema, at, "type", "patternProperties", "additionalProperties")
                [(pattern, value)] = _schemas(schema["patternProperties"], at).items()
                key = f"Annotated[str, Field(pattern={pattern!r})]"
                return f"dict[{key}, {self.of(value, at)}]"
            case "object" if schema.get("additionalProperties") is True:
                _only(schema, at, "type", "additionalProperties")
                return "dict[str, JsonValue]"
            case "string" if "pattern" in schema:
                _only(schema, at, "type", "pattern")
                return f"Annotated[str, Field(pattern={schema['pattern']!r})]"
            case "integer" | "number" if "minimum" in schema:
                _only(schema, at, "type", "minimum")
                return f"Annotated[{SCALARS[kind]}, Field(ge={schema['minimum']!r})]"
            case _ if kind in SCALARS:
                _only(schema, at, "type")
                return SCALARS[kind]
            case _:
                raise NotGenerated(f"{at} is of no type the generator reads ({kind})")

    def either(self, branches: Sequence[Schema], at: str) -> str:
        """The union of `branches`, words together."""
        if all("const" in branch for branch in branches):
            return f"Literal[{', '.join(repr(branch['const']) for branch in branches)}]"
        return " | ".join(self.of(branch, at) for branch in branches)

    def named(self, name: str) -> str:
        """The type declared as `name`, declared the first time it is asked for."""
        if name in self.names:
            return name
        if name not in self.definitions:
            raise NotGenerated(f"nothing defines {name}")
        self.names.add(name)
        schema = self.definitions[name]
        match schema:
            case {"x-llmlint-schema": _}:
                self.alias(name, self.of(schema, name), schema)
            case {"properties": _, "oneOf": branches}:
                shared = {key: value for key, value in schema.items() if key != "oneOf"}
                variants = self.variants(name, shared, _branches(branches, name))
                self.alias(name, " | ".join(variants), schema)
            case {"properties": _}:
                self.model(name, schema)
            case {"oneOf": [{"properties": _}, *_] as branches}:
                variants = self.variants(name, {}, _branches(branches, name))
                self.alias(name, " | ".join(variants), schema)
            case _:
                self.alias(name, self.of(schema, name), schema)
        return name

    def alias(self, name: str, shape: str, schema: Schema) -> None:
        """Declare `name` as another name for `shape`."""
        words = [str(schema.get("description", ""))]
        words += [
            f"- `{branch['const']}`: {branch['description']}"
            for branch in _branches(schema.get("oneOf", []), name)
            if "const" in branch and "description" in branch
        ]
        self.declared.append(f"type {name} = {shape}\n" + _docstring("\n".join(words)))

    def variants(self, name: str, shared: Schema, branches: Sequence[Schema]) -> Iterator[str]:
        """A model for each branch of a union, with the members all of them have."""
        common = _schemas(shared.get("properties", {}), name)
        for branch in branches:
            members = _schemas(branch.get("properties", {}), name)
            words = [
                each["const"] for each in members.values() if isinstance(each.get("const"), str)
            ]
            if not words:
                raise NotGenerated(f"a branch of {name} has no word that tells it from the others")
            variant = name + "".join(part.title() for part in re.split(r"[-_]", str(words[0])))
            required = [*_names(shared, name), *_names(branch, name)]
            merged = {**branch, "properties": common | members, "required": required}
            self.names.add(variant)
            self.model(variant, merged)
            yield variant

    def model(self, name: str, schema: Schema) -> None:
        """Declare `name` as a model of an object's members."""
        _only(schema, name, "type", "properties", "required", "additionalProperties")
        required = _names(schema, name)
        body = _docstring(str(schema.get("description", "")) or f"One `{name}`.")
        for member, each in _schemas(schema["properties"], name).items():
            at = f"{name}.{member}"
            if not member.isidentifier():
                raise NotGenerated(f"{at} is no name in Python")
            shape = self.of({key: value for key, value in each.items() if key not in SAID}, at)
            given = [] if member in required else ["default=None"]
            if given:
                shape += " | None"
            attribute = member
            if keyword.iskeyword(member):
                attribute += "_"
                given.append(f"alias={member!r}")
            body += f"{attribute}: {shape}{f' = Field({", ".join(given)})' if given else ''}\n"
            if "description" in each:
                body += _docstring(str(each["description"]))
        self.declared.append(f"class {name}(Document):\n" + textwrap.indent(body, "    "))


def _docstring(text: str) -> str:
    if not text:
        return ""
    raw = "r" if "\\" in text else ""
    return f'{raw}"""{text}"""\n' if '"""' not in text and not text.endswith('"') else f"{text!r}\n"


def documents(bundle: str) -> str:
    """The module holding a type for everything `bundle`, a schema bundle's text, describes."""
    read = _schema(json.loads(bundle), "the bundle")
    if read.get("title") != "Documents" or "$defs" not in read or "properties" not in read:
        raise NotGenerated(
            "it is no schema bundle: expected the title Documents, properties and $defs"
        )
    module = Module(_schemas(read["$defs"], "$defs"))
    for name, schema in _schemas(read["properties"], "properties").items():
        module.of({key: value for key, value in schema.items() if key not in SAID}, name)
    for name in module.definitions:
        module.named(name)
    exported = "".join(f"    {name!r},\n" for name in sorted(module.names))
    return (
        '"""Generated from the tool\'s schema bundle. Do not edit."""\n\n'
        "from __future__ import annotations\n\n"
        "from typing import Annotated, Literal\n\n"
        "from pydantic import BeforeValidator, Field, JsonValue\n\n"
        "from .program import Document, no_boolean\n\n"
        f"__all__ = [\n{exported}]\n\n\n" + "\n\n".join(module.declared)
    )


def generate(bundle: Path, package: Path, regenerate: str, arguments: Sequence[str]) -> int:
    """Write the generated modules of `package`, or with `--check` fail where one has drifted.

    Returns the process exit code: 0 done, 1 drifted or not generated, 2 a usage error.
    """
    if list(arguments) not in ([], ["--check"]):
        print("generate: give nothing, or --check", file=sys.stderr)
        return 2
    folder = package / "_generated"
    try:
        written = {
            folder / "__init__.py": "",
            folder / "documents.py": documents(bundle.read_text(encoding="utf-8")),
            folder
            / "program.py": "# Generated from tools/python/sdk_tools/program.py. Do not edit.\n"
            + PROGRAM.read_text(encoding="utf-8"),
        }
        drifted = [
            path
            for path, text in written.items()
            if not path.is_file() or path.read_text(encoding="utf-8") != text
        ]
        if not arguments:
            folder.mkdir(exist_ok=True)
            for path in drifted:
                path.write_text(written[path], encoding="utf-8", newline="\n")
            return 0
    except (OSError, ValueError, NotGenerated) as error:
        print(f"generate: {bundle}: {error}; mend it, then run {regenerate}", file=sys.stderr)
        return 1
    for path in drifted:
        print(
            f"generate: {path} is not what {bundle} generates; run {regenerate} and commit it",
            file=sys.stderr,
        )
    return 1 if drifted else 0
