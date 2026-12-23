import csearch

SUM = "int f(int a, int b) { return a + b; }"
GOTO = "int g() { goto end; end: return 1; }"


def test_from_source_reports_what_lowered():
    cb = csearch.CodeBase.from_source(SUM)
    assert (cb.lowered, cb.seen, cb.skipped, cb.rule_count) == (1, 1, [], 0)


def test_an_unsupported_function_is_listed_in_skipped_with_its_name():
    cb = csearch.CodeBase.from_source(SUM + "\n" + GOTO)
    assert (cb.lowered, cb.seen) == (1, 2)
    [(name, kind, start)] = cb.skipped
    assert name == "g" and kind
    assert start == len((SUM + "\n" + GOTO[: GOTO.index("goto")]).encode())


def test_an_empty_source_loads_nothing():
    cb = csearch.CodeBase.from_source("")
    assert (cb.lowered, cb.seen, cb.skipped) == (0, 0, [])


def test_every_error_class_derives_from_csearch_error():
    for name in ["PatternError", "RuleError", "SearchError", "SaturateError"]:
        assert issubclass(getattr(csearch, name), csearch.CSearchError)
