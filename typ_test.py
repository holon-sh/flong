from pathlib import Path

import pytest

from holon_sh_typ import Answered, Outcome, Refused, run

EXAMPLES = Path(__file__).with_name("examples")


@pytest.mark.parametrize(
    "request_name, outcome",
    [
        ("generate.json", Answered((EXAMPLES / "generate.answer").read_text())),
        ("malformed.json", Refused((EXAMPLES / "malformed.refusal").read_text())),
    ],
)
def test_run(request_name: str, outcome: Outcome) -> None:
    assert run((EXAMPLES / request_name).read_text()) == outcome
