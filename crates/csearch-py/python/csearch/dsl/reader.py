from collections.abc import Callable
from pathlib import Path
from typing import Self, cast

import yaml
from pydantic import (
    BaseModel,
    ConfigDict,
    Field,
    StrictBool,
    StrictFloat,
    StrictInt,
    StrictStr,
    ValidationError,
    field_validator,
    model_validator,
)

from csearch._native import CSearchError
from csearch.patterns import ExprPattern, StatementPattern, compile_expr
from csearch.rules import Rule
from csearch.types import When, YamlMapping

from .errors import SpecError
from .spec import LIMIT_MAX, Limits, SearchSpec, Source


class _Model(BaseModel):
    """Base of the file's sections: unknown keys are errors."""

    model_config = ConfigDict(extra="forbid", frozen=True)


def _c_checked[T](value: T, compile_it: Callable[[T], object]) -> T:
    """Returns `value` if `compile_it` accepts it; a csearch error becomes the `ValueError` Pydantic reports."""
    try:
        compile_it(value)
    except CSearchError as error:
        raise ValueError(str(error)) from error
    return value


class ConfigModel(_Model):
    """The `config` section: the saturation limits and `allow-skipped`, each optional."""

    node_limit: StrictInt = Field(
        default=Limits.node_limit, alias="node-limit", ge=0, le=LIMIT_MAX
    )
    iter_limit: StrictInt = Field(
        default=Limits.iter_limit, alias="iter-limit", ge=0, le=LIMIT_MAX
    )
    time_limit: StrictInt | StrictFloat = Field(
        default=Limits.time_limit,
        alias="time-limit",
        ge=0,
        le=LIMIT_MAX,
        allow_inf_nan=False,
    )

    allow_skipped: StrictBool = Field(default=False, alias="allow-skipped")

    def to_limits(self) -> Limits:
        """The section as `Limits`."""
        return Limits(self.node_limit, self.iter_limit, self.time_limit)


class SourceModel(_Model):
    """The `source` section: a file or inline text, exactly one."""

    filepath: StrictStr | None = None
    embedded: StrictStr | None = None

    @model_validator(mode="after")
    def _exactly_one(self) -> Self:
        if (self.filepath is None) == (self.embedded is None):
            raise ValueError("Give exactly one of filepath, embedded")
        return self

    def to_source(self, base: Path) -> Source:
        """The section as a `Source`; a relative file is taken from `base`."""
        if self.embedded is not None:
            return Source.embedded(self.embedded)
        return Source.file(base / cast(str, self.filepath))


class PatternModel(_Model):
    """The `pattern` section: an expression or a statement list, exactly one."""

    expression: StrictStr | None = None
    statement: StrictStr | None = None

    @field_validator("expression")
    @classmethod
    def _valid_expression(cls, value: str | None) -> str | None:
        return (
            None
            if value is None
            else _c_checked(value, lambda text: ExprPattern(text).compile())
        )

    @field_validator("statement")
    @classmethod
    def _valid_statement(cls, value: str | None) -> str | None:
        return (
            None
            if value is None
            else _c_checked(value, lambda text: StatementPattern(text).compile())
        )

    @model_validator(mode="after")
    def _exactly_one(self) -> Self:
        if (self.expression is None) == (self.statement is None):
            raise ValueError("Give exactly one of expression, statement")
        return self

    def to_pattern(self) -> ExprPattern | StatementPattern:
        """The section as a pattern object."""
        if self.expression is not None:
            return ExprPattern(self.expression)
        return StatementPattern(cast(str, self.statement))


class WhenModel(_Model):
    """A rule's condition, as the Rust side takes it."""

    condition: StrictStr
    args: list[StrictStr]


class RuleModel(_Model):
    """One entry of `rules`."""

    name: StrictStr
    lhs: StrictStr
    rhs: StrictStr
    when: WhenModel | None = None
    lhs_tag: StrictStr | None = None
    rhs_tag: StrictStr | None = None

    @field_validator("lhs", "rhs")
    @classmethod
    def _valid_side(cls, value: str) -> str:
        return _c_checked(value, lambda text: compile_expr(text, wildcards=False))

    def to_rule(self) -> Rule:
        """The entry as a `Rule`."""
        when: When | None = None
        if self.when is not None:
            when = {"condition": self.when.condition, "args": list(self.when.args)}
        return Rule(self.name, self.lhs, self.rhs, when, self.lhs_tag, self.rhs_tag)


class SpecFile(_Model):
    """The whole file."""

    config: ConfigModel = ConfigModel()
    source: SourceModel
    pattern: PatternModel
    rules: list[RuleModel] = []

    def to_spec(self, base: Path) -> SearchSpec:
        """The file as a `SearchSpec`; a relative source file is taken from `base`."""
        rules = tuple(rule.to_rule() for rule in self.rules)
        return SearchSpec(
            self.source.to_source(base),
            self.pattern.to_pattern(),
            rules,
            self.config.to_limits(),
            self.config.allow_skipped,
        )


def _where(location: tuple[int | str, ...]) -> str:
    """Writes a Pydantic error location as `rules[1].lhs`."""
    where = ""
    for part in location:
        where += (
            f"[{part}]" if isinstance(part, int) else (f".{part}" if where else part)
        )
    return where


def _spec_error(error: ValidationError, path: Path) -> SpecError:
    """Turns the first problem Pydantic found into a `SpecError` that starts with its location, or the file when it has none."""
    first = error.errors(include_url=False)[0]
    message = first["msg"].removeprefix("Value error, ")
    return SpecError(f"{_where(first['loc']) or path.absolute()}: {message}")


def _read_yaml(path: Path) -> YamlMapping:
    try:
        with path.open(encoding="utf-8") as file:
            data = yaml.safe_load(file)
            return cast(YamlMapping, data)
    except OSError as error:
        raise SpecError(f"{path.absolute()}: {error.strerror}") from error
    except UnicodeDecodeError as error:
        raise SpecError(
            f"{path.absolute()}: not a UTF-8 text file ({error.reason})"
        ) from error
    except yaml.YAMLError as error:
        raise SpecError(f"{path.absolute()}: invalid YAML: {error}") from error


def read_spec(path: str | Path) -> SearchSpec:
    """Reads and validates the YAML file at `path` into a `SearchSpec`."""
    path = Path(path)
    try:
        spec_file = SpecFile.model_validate(_read_yaml(path))
    except ValidationError as error:
        raise _spec_error(error, path) from error

    return spec_file.to_spec(path.resolve().parent)
