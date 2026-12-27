"""What the generator writes, imported and used as an SDK's own module is."""

import importlib
import json
import sys
from collections.abc import Iterator
from pathlib import Path
from types import ModuleType

import pytest
from pydantic import TypeAdapter, ValidationError

from sdk_tools.generate import NotGenerated, documents, generate

NOTE = {
    "description": "One note.",
    "type": "object",
    "properties": {
        "id": {"$ref": "#/$defs/Id", "description": "Its id."},
        "kind": {"$ref": "#/$defs/Kind"},
        "tags": {"type": "array", "items": {"type": "string"}},
        "labels": {
            "type": "object",
            "additionalProperties": False,
            "patternProperties": {"^k": {"type": ["integer", "null"], "minimum": 0}},
        },
        "pass": {"type": "number", "minimum": 0},
        "raw": {"type": "array", "items": True},
        "theirs": {"$ref": "#/$defs/Theirs"},
        "extra": {"type": "object", "additionalProperties": True},
        "later": {"type": "boolean"},
        "form": {"type": "integer", "const": 1},
    },
    "required": ["id", "kind", "tags", "labels", "pass", "raw", "theirs"],
}
BUNDLE = {
    "title": "Documents",
    "properties": {"note": {"$ref": "#/$defs/Note"}, "wish": {"$ref": "#/$defs/Wish"}},
    "$defs": {
        "Id": {"description": 'An id, "quoted"', "type": "string", "pattern": "^n-\\d+$"},
        "Kind": {
            "oneOf": [
                {"type": "string", "const": "big", "description": "Large."},
                {"type": "string", "const": "small"},
            ]
        },
        "Mood": {"type": "string", "enum": ["glad", "sad"]},
        "Theirs": {"type": "object", "additionalProperties": True, "x-llmlint-schema": "run"},
        "Note": NOTE,
        "Wish": {
            "type": "object",
            "properties": {"id": {"type": "integer"}, "mood": {"$ref": "#/$defs/Mood"}},
            "required": ["id"],
            "oneOf": [
                {
                    "type": "object",
                    "properties": {"is": {"const": "for-good"}, "note": {"$ref": "#/$defs/Note"}},
                    "required": ["is", "note"],
                },
                {"type": "object", "properties": {"is": {"const": "idle"}}, "required": ["is"]},
            ],
        },
        "Answer": {
            "oneOf": [
                {"type": "object", "properties": {"say": {"const": "yes"}}, "required": ["say"]},
                {"type": "object", "properties": {"say": {"const": "no"}}, "required": ["say"]},
            ]
        },
    },
}
A_NOTE = {
    "id": "n-1",
    "kind": "big",
    "tags": ["a"],
    "labels": {"k": None, "k2": 2},
    "pass": 0.5,
    "raw": [1, {"b": None}],
    "theirs": {"id": 1},
}


@pytest.fixture
def package(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[Path]:
    (tmp_path / "bundle.json").write_text(json.dumps(BUNDLE), encoding="utf-8")
    folder = tmp_path / "made_up_sdk"
    folder.mkdir()
    monkeypatch.syspath_prepend(str(tmp_path))
    yield folder
    for name in [name for name in sys.modules if name.startswith("made_up_sdk")]:
        del sys.modules[name]


def written(package: Path) -> ModuleType:
    assert generate(package.parent / "bundle.json", package, "the generator", []) == 0
    return importlib.import_module("made_up_sdk._generated.documents")


def test_a_document_is_read_and_dumped_as_it_was_written(package: Path) -> None:
    module = written(package)
    for given in (A_NOTE, A_NOTE | {"later": True, "form": 1, "extra": {"a": [None, 1.5]}}):
        note = module.Note.model_validate_json(json.dumps(given | {"unknown": 1}))
        assert note.model_dump(mode="json", exclude_unset=True) == given
    assert module.Note.__doc__ == "One note."
    wish = TypeAdapter(module.Wish)
    for given in ({"id": 1, "is": "idle"}, {"id": 1, "is": "for-good", "note": A_NOTE}):
        read = wish.validate_python(given)
        assert read.model_dump(mode="json", exclude_unset=True) == given
    assert type(TypeAdapter(module.Answer).validate_python({"say": "no"})) is module.AnswerNo


@pytest.mark.parametrize(
    "wrong",
    [{"id": "m-1"}, {"kind": "wide"}, {"tags": [1]}, {"labels": {"x": 1}}, {"labels": {"k": -1}},
     {"pass": -1}, {"raw": None}, {"theirs": []}, {"extra": []}, {"later": "yes"},
     {"form": 2}, {"form": True}],
)  # fmt: skip
def test_what_the_schema_does_not_allow_is_refused(package: Path, wrong: dict) -> None:
    with pytest.raises(ValidationError):
        written(package).Note.model_validate_json(json.dumps(A_NOTE | wrong))


@pytest.mark.parametrize(
    ("shape", "why"),
    [
        ({"type": "string", "maxLength": 3}, "N has maxLength"),
        ({"type": "tuple"}, "N is of no type the generator reads"),
        ({"$ref": "#/$defs/Gone"}, "nothing defines Gone"),
        ({"type": "object", "properties": {"a-b": {"type": "string"}}}, "N.a-b is no name"),
        ({"oneOf": [{"properties": {"a": {"type": "string"}}}]}, "tells it from the others"),
        ({"anyOf": 3}, "is no list of schemas"),
        ({"type": "object", "properties": {"a": 3}}, "N.a is no schema"),
        ({"type": "object", "properties": {}, "required": "a"}, "no list of names"),
    ],
)
def test_a_shape_it_does_not_know_stops_it(shape: dict, why: str) -> None:
    bundle = {"title": "Documents", "properties": {}, "$defs": {"N": shape}}
    with pytest.raises(NotGenerated, match=why):
        documents(json.dumps(bundle))


def test_check_passes_on_what_was_written_and_names_what_drifted(
    package: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    bundle = package.parent / "bundle.json"
    written(package)
    assert generate(bundle, package, "the generator", ["--check"]) == 0
    assert capsys.readouterr().err == ""
    for name in ("documents.py", "program.py"):
        path = package / "_generated" / name
        text = path.read_text(encoding="utf-8")
        path.write_text(text + "# By hand.\n", encoding="utf-8")
        assert generate(bundle, package, "the generator", ["--check"]) == 1
        said = capsys.readouterr().err
        assert f"{path} is not what" in said
        assert "run the generator and commit it" in said
        path.write_text(text, encoding="utf-8")

    renamed = bundle.read_text(encoding="utf-8").replace('"tags"', '"words"')
    bundle.write_text(renamed, encoding="utf-8")
    assert generate(bundle, package, "the generator", ["--check"]) == 1
    assert generate(bundle, package, "the generator", ["--chek"]) == 2
    for broken in ("{", '{"title": "Note"}'):
        bundle.write_text(broken, encoding="utf-8")
        assert generate(bundle, package, "the generator", []) == 1
        assert "mend it, then run the generator" in capsys.readouterr().err
