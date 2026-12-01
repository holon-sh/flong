# typ for Python

```bash
uv add typr
```

```python
from pathlib import Path
from typr import run

outcome = run(Path("examples/generate.json").read_text())
```

`run` takes a request and returns `Answered(answer)` or `Refused(reason)`.
