# Hill-climb log

Every attempt is logged here, including the ones that fail. The plan is in [HILLCLIMB.md](../HILLCLIMB.md), and each round's directory records its change, predictions and gates.

| Round | Change | Gates | Result | Decision |
|---|---|---|---|---|
| 1 | Python stub shown instead of the module ([r1](r1/change.md)) | Fixed before the run | All four pass: cache reads per turn −29.3%, cost per turn −9.1% [−12.7%, −5.4%], turns +0.01, 395 = 395 passed. Cost per episode −8.7% [−12.4%, −4.8%]. Unexplained: wall time +3.9% ([result](r1/result.md)) | Kept |
| – | Client-side argument check removed, without a round, as a simplification | None | It refused one call in 1,584 episodes, which the server would also have rejected | Removed (not in PR #41) |
