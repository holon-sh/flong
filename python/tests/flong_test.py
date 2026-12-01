from pathlib import Path

import pytest
from flong import Answered, Outcome, Refused, run

EXAMPLES = Path(__file__).parents[2] / "examples"


@pytest.mark.parametrize(
    "request_name, outcome",
    [
        ("generate-typescript.json", Answered((EXAMPLES / "generate-typescript.answer").read_text())),
        ("malformed.json", Refused((EXAMPLES / "malformed.refusal").read_text())),
    ],
)
def test_run(request_name: str, outcome: Outcome) -> None:
    assert run((EXAMPLES / request_name).read_text()) == outcome
