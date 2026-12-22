import pytest

import csearch
from csearch.dsl.errors import SpecError
from csearch.dsl.spec import Limits, Source

SRC = "int f(int a) { return a + 2; }"


def test_limits_default_to_the_native_values():
    assert (Limits.node_limit, Limits.iter_limit, Limits.time_limit) == (100_000, 30, 60.0)
    assert Limits() == Limits(100_000, 30, 60.0)


@pytest.mark.parametrize(
    "kwargs, key",
    [
        ({"node_limit": -1}, "config.node-limit"),
        ({"iter_limit": True}, "config.iter-limit"),
        ({"time_limit": "x"}, "config.time-limit"),
        ({"time_limit": -0.5}, "config.time-limit"),
    ],
)
def test_a_bad_limit_is_a_spec_error_naming_its_key(kwargs, key):
    with pytest.raises(SpecError, match=key):
        Limits(**kwargs)


def test_an_integer_time_limit_is_kept_as_a_float():
    assert Limits(time_limit=5).time_limit == 5.0


def test_an_embedded_source_loads():
    [match] = Source.embedded(SRC).load().search("?x + 2")
    assert match.spans[0].text == "a + 2"


def test_a_file_source_loads(tmp_path):
    path = tmp_path / "f.c"
    path.write_text(SRC)
    assert len(Source.file(path).load().search("?x + 2")) == 1


def test_a_spec_error_is_a_csearch_error():
    assert issubclass(SpecError, csearch.CSearchError)
