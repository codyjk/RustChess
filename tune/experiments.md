# Experiment Backlog

The ideas for the Elo hill-climb, in order of priority. Each idea gets its own branch
(`exp/<name>`), passes the gates (`make test`, `make perft-suite`, `make lint`, a new bench
count), and plays an SPRT against `main` with `make sprt CAND=exp/<name>`. A correctness fix uses
the bounds `--elo0 -10 --elo1 0`. Other changes use the default bounds `[0, 10]`. `ledger.tsv` has the
results. Merge only when the SPRT accepts H1 and the candidate has 0 abnormal endings.

## Queue

| Idea | Branch | Status |
| --- | --- | --- |
| Repetition detection in the search path, from a position history in `Board` | `exp/search-repetition` | tested, bench 3385237 |
| Evaluation refactor: one weight table, one taper (prerequisite for Texel) | `texel` | tested, bench 3403905 |
| Texel tuning of all evaluation weights | `texel` | tuner written, needs data |
| Killer moves for quiet moves only (history is already quiet only) | `exp/quiet-killers` | written |
| Mate scores: one convention (`MATE - ply`), and TT scores relative to the node | `exp/mate-scores` | written |
| Quiescence search in check: search all evasions, no stand pat | `exp/qsearch-evasions` | written |
| Order losing captures (SEE < 0) after the quiet moves | | |
| Score each move one time for each node, not in each `pick_next` comparison | | |
| LMR: reduce less at PV nodes and for killers, more for moves with a bad history | | |
| Counter-move heuristic | | |
| Time management: more time when the best move changes between iterations | | |
| SPSA of the search constants (RFP, futility, LMP, null move, aspiration, LMR) | | |
| Rook and queen mobility, king attacks by all pieces (tune with Texel) | | |

## Done

| Idea | Result |
| --- | --- |
| Quiescence search in minimax form (it was negamax) | +626 Elo |
| One UCI engine for the session, TT root store at the completed depth | +200 Elo |
| Symmetric evaluation (black PST index, mate constant) | +4.3 Elo, no regression |
| TT bound type from the original beta at minimizing nodes | -14.9 Elo, rejected |
| En passant capture of a checking pawn, and the hash fixes | +8.2 Elo, no regression |
| SEE: skip losing captures in the quiescence search | +36.9 Elo |
